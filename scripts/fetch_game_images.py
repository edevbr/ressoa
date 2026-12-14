#!/usr/bin/env python3
"""Baixa e prepara as imagens dos jogos para o seletor de presets do Ressoa.

Entrada: banco do Sonar (somente leitura), tabela `configs`, presets de jogo (vad = 1).
Saída:   assets/games/<slug>.jpg (368x172, JPEG q82), assets/games/images.toml
         e docs/creditos-imagens.md.

Regras: no máximo 4 requisições por segundo (1 a cada 1,6 s para appdetails da Steam,
que tem limite próprio), User-Agent identificável, 4 tentativas, cache em %TEMP%
(apague a pasta para forçar novo download), teto de 25 MB em assets/games.

Uso: python scripts/fetch_game_images.py [--db CAMINHO]
"""
from __future__ import annotations

import argparse
import hashlib
import html
import io
import json
import re
import sqlite3
import sys
import tempfile
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image, ImageOps, ImageStat

ROOT = Path(__file__).resolve().parent.parent
GAMES_DIR = ROOT / "assets" / "games"
TOML_PATH = GAMES_DIR / "images.toml"
DOC_PATH = ROOT / "docs" / "creditos-imagens.md"
DEFAULT_DB = Path(r"C:\Users\Evandro\sonar-re\runtime\database.db")
CACHE_DIR = Path(tempfile.gettempdir()) / "ressoa-game-images"
USER_AGENT = "RessoaGameImageFetcher/1.0 (projeto pessoal Ressoa, Evandro)"
MIN_INTERVAL = 0.25  # 4 requisições por segundo
DETAILS_INTERVAL = 1.6  # appdetails da Steam limita ~200 por 5 minutos
CARD = (368, 172)
QUALITY = 82
MAX_TOTAL_BYTES = 25 * 1024 * 1024
STEAM_HEADER = "https://cdn.cloudflare.steamstatic.com/steam/apps/{}/header.jpg"
STEAM_SEARCH = "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US"
STEAM_DETAILS = "https://store.steampowered.com/api/appdetails?appids={}&filters=basic&l=english&cc=US"

# Presets que não são jogos: o seletor desenha o cartão com iniciais.
GENERIC_NAMES = {"flat", "fps footsteps"}
GENERIC_PREFIXES = ("music:", "movie:")

# Decisões manuais de appid: nome do preset -> (appid, motivo).
_CS2 = (730, "Counter-Strike 2, o mesmo appid do CS:GO desde 2023")
STEAM_OVERRIDES = {
    "CS2 Pro Preset": _CS2,
    "CS:GO Pro Preset": _CS2,
    "CS:GO by Valve": _CS2,
    # game_ids lista F1 22, 23 e 24 sem ordem de preferência; fica o mais recente.
    "F1 by Mercedes-AMG Petronas Esports Team": (2488620, "F1 24, o mais recente entre os três de game_ids"),
}
# Termos de busca para abreviações que a loja não entende.
SEARCH_ALIASES = {"COD Warzone": "Call of Duty Warzone"}
# Appids da busca que são outro jogo com o mesmo nome (CrossFire da Smilegate não está na Steam).
STEAM_REJECT = {4687500: "'Crossfire' da Steam é outro jogo, não o CrossFire da Smilegate"}
# Presets cujo game_ids tem um appid que não existe na Steam (Minecraft, appid 167297): vai direto à fonte.
SOURCE_FIRST = {"Minecraft"}
# Motivos de ficar sem imagem (jogos fora da Steam sem arte oficial utilizável em fonte estável).
NO_IMAGE_NOTES = {
    "CrossFire": "fora da Steam (o appid 4687500 'Crossfire' é outro jogo e foi rejeitado); o site oficial só expõe logotipo em SVG",
    "Escape from Tarkov: Arena": "fora da Steam; o site oficial não expõe og:image",
    "Genshin Impact": "fora da Steam; nem a Epic nem o site oficial oferecem arte horizontal utilizável",
    "Hytale": "fora da Steam; as imagens do site são de notas de atualização, sem arte-chave estável",
    "Star citizen": "fora da Steam; o site oficial só oferece logotipo sobre fundo branco",
    "XDefiant": "fora da Steam; o site da Ubisoft só tem imagem genérica da empresa",
}

# Fontes fora da Steam: nome do preset (minúsculo) -> chave de SOURCES.
SOURCE_RULES = [
    (r"^fortnite", "fortnite"),
    (r"^alan wake 2$", "alan-wake-2"),
    (r"^roblox$", "roblox"),
    (r"^world of warcraft$", "world-of-warcraft"),
    (r"^hearthstone$", "hearthstone"),
    (r"^lineage 2$", "lineage-2"),
    (r"^valorant", "valorant"),
    (r"^league of legends$", "league-of-legends"),
    (r"^minecraft$", "minecraft"),
]
SOURCES = {
    "fortnite": {"kind": "epic", "slug": "fortnite", "label": "Epic Games Store (arte oficial do Fortnite)"},
    "alan-wake-2": {"kind": "epic", "slug": "alan-wake-2", "label": "Epic Games Store (arte oficial do Alan Wake 2)"},
    "minecraft": {
        "kind": "ms",
        "pfn": "MICROSOFT.MINECRAFTUWP_8WEKYB3D8BBWE",
        "label": "Microsoft Store (arte oficial do Minecraft)",
    },
    "roblox": {
        "kind": "ms",
        "pfn": "ROBLOXCORPORATION.ROBLOX_55NM5EH3CM0PR",
        "label": "Microsoft Store (arte oficial do Roblox)",
    },
    "world-of-warcraft": {
        "kind": "og",
        "page": "https://worldofwarcraft.blizzard.com/en-us/",
        "label": "Site oficial worldofwarcraft.blizzard.com (og:image)",
    },
    "hearthstone": {
        "kind": "og",
        "page": "https://hearthstone.blizzard.com/en-us",
        "label": "Site oficial hearthstone.blizzard.com (og:image)",
    },
    "lineage-2": {
        "kind": "og",
        "page": "https://www.lineage2.com/",
        "label": "Site oficial lineage2.com (og:image)",
    },
    "valorant": {
        "kind": "logo",
        "file": "Valorant logo - pink color version.svg",
        "bg": (15, 25, 35),
        "label": "Wikimedia Commons, logotipo em domínio público (PD-textlogo, marca registrada da Riot Games)",
    },
    "league-of-legends": {
        "kind": "logo",
        "file": "League of Legends 2019 vector.svg",
        "bg": (1, 10, 19),
        "label": "Wikimedia Commons, logotipo em domínio público (PD-textlogo, marca registrada da Riot Games)",
    },
}

EDITION_WORDS = {
    "edition", "remastered", "remake", "definitive", "deluxe", "goty", "complete",
    "ultimate", "standard", "collection", "enhanced", "game", "year", "of", "the",
}
ROMAN = {"ii": "2", "iii": "3", "iv": "4", "vi": "6", "vii": "7", "viii": "8", "ix": "9"}


@dataclass
class Decision:
    name: str
    group: str | None  # chave do grupo de imagem ("steam:123", "src:fortnite") ou None
    how: str  # como foi resolvido
    note: str = ""  # detalhe para o relatório
    appids: list[int] = field(default_factory=list)  # candidatos Steam, escolhido primeiro
    nonstandard: bool = False  # correspondência que merece conferência


@dataclass
class Group:
    key: str
    presets: list[str] = field(default_factory=list)
    appids: list[int] = field(default_factory=list)
    slug: str = ""
    origin: str = ""  # texto de origem para os créditos
    url: str = ""
    error: str = ""


# ---------------------------------------------------------------- rede

class Http:
    def __init__(self) -> None:
        CACHE_DIR.mkdir(parents=True, exist_ok=True)
        self.last = 0.0
        self.last_details = 0.0
        self.requests = 0

    def _wait(self, details: bool) -> None:
        now = time.monotonic()
        wait = MIN_INTERVAL - (now - self.last)
        if details:
            wait = max(wait, DETAILS_INTERVAL - (now - self.last_details))
        if wait > 0:
            time.sleep(wait)
        self.last = time.monotonic()
        if details:
            self.last_details = self.last

    def get(self, url: str, details: bool = False) -> bytes | None:
        key = CACHE_DIR / hashlib.sha1(url.encode()).hexdigest()
        missing = Path(str(key) + ".404")
        if key.exists():
            return key.read_bytes()
        if missing.exists():
            return None
        for attempt in range(4):
            self._wait(details)
            self.requests += 1
            try:
                req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"})
                with urllib.request.urlopen(req, timeout=30) as resp:
                    data = resp.read()
                key.write_bytes(data)
                return data
            except urllib.error.HTTPError as err:
                if err.code in (404, 410):
                    missing.write_bytes(b"")
                    return None
                time.sleep(15 if err.code == 429 else 2**attempt)
            except (urllib.error.URLError, OSError):
                time.sleep(2**attempt)
        return None

    def json(self, url: str, details: bool = False):
        data = self.get(url, details)
        if data is None:
            return None
        try:
            return json.loads(data)
        except ValueError:
            return None


# ---------------------------------------------------------------- nomes

def norm_tokens(text: str) -> list[str]:
    text = re.sub(r"[™®©]", "", text)
    text = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode()
    text = text.lower().replace("&", " and ")
    return [ROMAN.get(t, t) for t in re.findall(r"[a-z0-9]+", text)]


def core_tokens(text: str) -> set[str]:
    return {t for t in norm_tokens(text) if t not in EDITION_WORDS}


def clean_name(name: str) -> str:
    name = re.sub(r"[™®©]", "", name)
    name = re.sub(r"\s+by\s+.+$", "", name, flags=re.I)
    name = re.sub(r"\b(pro preset|competitive|footsteps|immersive)\b", "", name, flags=re.I)
    return re.sub(r"\s+", " ", name).strip(" -:")


def slugify(text: str) -> str:
    return "-".join(norm_tokens(text)) or "jogo"


def strong_match(clean: str, found: str) -> bool:
    a, b = core_tokens(clean), core_tokens(found)
    return bool(a) and a == b


def similarity(a: str, b: str) -> float:
    ta, tb = core_tokens(a), core_tokens(b)
    return len(ta & tb) / len(ta | tb) if ta and tb else 0.0


def is_generic(name: str) -> bool:
    low = name.lower()
    return low in GENERIC_NAMES or low.startswith(GENERIC_PREFIXES)


def steam_ids(game_ids: str) -> list[int]:
    out: list[int] = []
    for part in game_ids.split(","):
        m = re.fullmatch(r"\s*1_(\d+)\s*", part)
        if m and int(m.group(1)) not in out:
            out.append(int(m.group(1)))
    return out


# ---------------------------------------------------------------- resolução

def app_details(http: Http, appid: int) -> dict | None:
    data = http.json(STEAM_DETAILS.format(appid), details=True)
    entry = (data or {}).get(str(appid))
    return entry.get("data") if entry and entry.get("success") else None


def steam_decision(name: str, appids: list[int], how: str, note: str, nonstandard: bool = False) -> Decision:
    return Decision(name, f"steam:{appids[0]}", how, note, appids, nonstandard)


def pick_among(http: Http, name: str, cands: list[int]) -> Decision:
    if len(cands) == 1:
        return steam_decision(name, cands, "game_ids", f"1_{cands[0]}")
    clean = clean_name(name)
    scored = []
    for idx, appid in enumerate(cands):
        det = app_details(http, appid)
        if det and det.get("type") == "game":
            scored.append((similarity(clean, det.get("name", "")), -idx, appid, det.get("name", "")))
    if scored:
        best = max(scored)
        if best[0] > 0:
            order = [best[2]] + [a for a in cands if a != best[2]]
            note = f"escolhido {best[2]} \"{best[3]}\" entre {cands}"
            return steam_decision(name, order, "game_ids (vários, escolha por nome)", note, True)
    note = f"nenhum nome bateu, usado o primeiro de {cands}"
    return steam_decision(name, cands, "game_ids (vários, primeiro)", note, True)


def search_steam(http: Http, name: str) -> Decision | None:
    clean = clean_name(name)
    term = SEARCH_ALIASES.get(name, clean)
    data = http.json(STEAM_SEARCH.format(urllib.parse.quote(term)))
    for item in (data or {}).get("items", []):
        if item.get("type") == "app" and item["id"] not in STEAM_REJECT and strong_match(term, item.get("name", "")):
            note = f"busca \"{term}\" achou {item['id']} \"{item['name']}\""
            return steam_decision(name, [int(item["id"])], "busca da loja", note, True)
    return None


def source_decision(name: str) -> Decision | None:
    for pattern, key in SOURCE_RULES:
        if re.search(pattern, name.lower()):
            return Decision(name, f"src:{key}", "fonte oficial fora da Steam", SOURCES[key]["label"], [], True)
    return None


def resolve(http: Http, name: str, game_ids: str) -> Decision:
    if is_generic(name):
        return Decision(name, None, "sem imagem", "preset genérico (não é um jogo)")
    if name in SOURCE_FIRST and (decision := source_decision(name)):
        return decision
    if name in STEAM_OVERRIDES:
        appid, why = STEAM_OVERRIDES[name]
        return steam_decision(name, [appid], "override manual", f"appid {appid}: {why}", True)
    cands = steam_ids(game_ids)
    if cands:
        return pick_among(http, name, cands)
    return search_steam(http, name) or source_decision(name) or Decision(
        name, None, "sem imagem", NO_IMAGE_NOTES.get(name, "sem appid na Steam, sem busca forte e sem fonte oficial segura")
    )


# ---------------------------------------------------------------- imagens

def open_image(data: bytes) -> Image.Image | None:
    try:
        img = Image.open(io.BytesIO(data))
        img.load()
        return img
    except (OSError, ValueError):
        return None


def is_flat(img: Image.Image) -> bool:
    """Placeholder cinza do CDN (header.jpg legado de alguns jogos novos): quase sem variação."""
    return ImageStat.Stat(img.convert("L")).stddev[0] < 4


def og_image(http: Http, page: str) -> str | None:
    body = http.get(page)
    if body is None:
        return None
    text = body.decode("utf-8", "replace")
    for tag in re.findall(r"<meta[^>]+>", text, re.I):
        if re.search(r"property=[\"']og:image[\"']", tag, re.I):
            m = re.search(r"content=[\"']([^\"']+)", tag)
            if m and m.group(1):
                return urllib.parse.urljoin(page, html.unescape(m.group(1)))
    return None


def epic_url(http: Http, slug: str) -> str | None:
    api = f"https://store-content-ipv4.ak.epicgames.com/api/en-US/content/products/{slug}"
    data = http.json(api)
    try:
        return data["pages"][0]["data"]["hero"]["backgroundImageUrl"]
    except (TypeError, KeyError, IndexError):
        return None


def ms_url(http: Http, pfn: str) -> str | None:
    api = (
        "https://displaycatalog.mp.microsoft.com/v7.0/products/lookup?alternateId=PackageFamilyName"
        f"&value={pfn}&market=US&languages=en-US&fieldsTemplate=Details"
    )
    data = http.json(api)
    try:
        images = data["Products"][0]["LocalizedProperties"][0]["Images"]
    except (TypeError, KeyError, IndexError):
        return None
    wide = [i for i in images if i["ImagePurpose"] in ("Hero", "SuperHeroArt", "TitledHeroArt") and i["Width"] >= 1000]
    wide.sort(key=lambda i: (abs(i["Width"] / i["Height"] - CARD[0] / CARD[1]), -i["Width"]))
    return "https:" + wide[0]["Uri"] if wide else None


def logo_card(img: Image.Image, bg: tuple[int, int, int]) -> Image.Image:
    img = img.convert("RGBA")
    box = img.getchannel("A").getbbox()
    if box:
        img = img.crop(box)
    scale = min(CARD[0] * 0.72 / img.width, CARD[1] * 0.66 / img.height)
    img = img.resize((max(1, round(img.width * scale)), max(1, round(img.height * scale))), Image.LANCZOS)
    card = Image.new("RGBA", CARD, bg + (255,))
    card.alpha_composite(img, ((CARD[0] - img.width) // 2, (CARD[1] - img.height) // 2))
    return card.convert("RGB")


def cover(img: Image.Image) -> Image.Image:
    return ImageOps.fit(img.convert("RGB"), CARD, Image.LANCZOS, centering=(0.5, 0.4))


def header_urls(http: Http, appid: int):
    yield STEAM_HEADER.format(appid)
    det = app_details(http, appid)  # só consultado se o header.jpg legado falhar
    url = (det or {}).get("header_image", "").split("?")[0]
    if url:
        yield url


def steam_image(http: Http, group: Group) -> Image.Image | None:
    for appid in group.appids:
        for url in header_urls(http, appid):
            data = http.get(url)
            img = open_image(data) if data else None
            if img and not is_flat(img):
                group.appids = [appid] + [a for a in group.appids if a != appid]
                group.url = url
                group.origin = f"Steam CDN, appid {appid} (header.jpg)"
                return cover(img)
    group.error = f"header.jpg indisponível para {group.appids}"
    return None


def source_image(http: Http, group: Group) -> Image.Image | None:
    src = SOURCES[group.key[4:]]
    group.origin = src["label"]
    if src["kind"] == "logo":
        url = "https://commons.wikimedia.org/wiki/Special:FilePath/" + urllib.parse.quote(src["file"]) + "?width=800"
    elif src["kind"] == "epic":
        url = epic_url(http, src["slug"])
    elif src["kind"] == "ms":
        url = ms_url(http, src["pfn"])
    else:
        url = og_image(http, src["page"])
    data = http.get(url) if url else None
    img = open_image(data) if data else None
    if not img:
        group.error = f"não foi possível obter a imagem de {group.key}"
        return None
    group.url = url
    return logo_card(img, src["bg"]) if src["kind"] == "logo" else cover(img)


def build_groups(decisions: list[Decision]) -> dict[str, Group]:
    groups: dict[str, Group] = {}
    for d in decisions:
        if d.group is None:
            continue
        g = groups.setdefault(d.group, Group(d.group))
        g.presets.append(d.name)
        for a in d.appids:
            if a not in g.appids:
                g.appids.append(a)
    used: set[str] = set()
    for g in groups.values():
        if g.key.startswith("src:"):
            base = g.key[4:]
        else:
            base = slugify(max((clean_name(p) for p in g.presets), key=lambda n: (len(n), n)))
        slug = base if base not in used else f"{base}-{g.key.split(':')[1]}"
        used.add(slug)
        g.slug = slug
    return groups


def fetch_all(http: Http, groups: dict[str, Group]) -> None:
    GAMES_DIR.mkdir(parents=True, exist_ok=True)
    total = len(groups)
    for n, g in enumerate(groups.values(), 1):
        img = source_image(http, g) if g.key.startswith("src:") else steam_image(http, g)
        if img:
            img.save(GAMES_DIR / f"{g.slug}.jpg", "JPEG", quality=QUALITY, optimize=True)
        print(f"[{n}/{total}] {g.slug}: {'ok' if img else 'FALHOU ' + g.error}", flush=True)


# ---------------------------------------------------------------- saída

def toml_str(text: str) -> str:
    return json.dumps(text, ensure_ascii=False)


def write_toml(entries: dict[str, str]) -> None:
    lines = [
        "# Gerado por scripts/fetch_game_images.py. Não edite à mão.",
        "# Chave: nome exato do preset no Sonar. Valor: caminho relativo a assets/.",
        "[images]",
    ]
    lines += [f"{toml_str(k)} = {toml_str(v)}" for k, v in sorted(entries.items())]
    TOML_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def cell(text: str) -> str:
    return text.replace("|", "\\|")


def write_doc(decisions: list[Decision], groups: dict[str, Group], entries: dict[str, str]) -> None:
    shipped = set(entries.values())
    ok = [g for g in groups.values() if f"games/{g.slug}.jpg" in shipped]
    ok.sort(key=lambda g: g.slug)
    missing = [d for d in decisions if d.name not in entries]
    out = [
        "# Créditos das imagens dos jogos",
        "",
        "Autor: Evandro. Gerado por `scripts/fetch_game_images.py`.",
        "",
        "As artes e os nomes dos jogos são marcas e obras de seus respectivos donos e editoras. Elas ficam em "
        "`assets/games/` somente para identificar o jogo no seletor de presets do Ressoa (uso nominativo), sem "
        "qualquer vínculo ou endosso. Nenhuma imagem é redistribuída como produto à parte. Se algum titular "
        "pedir a remoção, basta apagar o arquivo e a linha correspondente em `images.toml`: a interface volta a "
        "desenhar o cartão com as iniciais.",
        "",
        "## Origem",
        "",
        "- **Steam CDN**: `header.jpg` do appid do jogo (460x215, reduzido para 368x172). O appid vem de `game_ids` "
        "do banco do Sonar (`1_<appid>`); sem ele, da busca pública da loja, só com nome idêntico após normalização.",
        "- **Epic Games Store**: imagem principal da página oficial do produto (API pública de conteúdo da loja).",
        "- **Microsoft Store**: arte oficial do produto no catálogo público (consulta por PackageFamilyName).",
        "- **Site oficial**: imagem `og:image` da página do jogo.",
        "- **Wikimedia Commons**: logotipos em domínio público por simplicidade (PD-textlogo), compostos sobre fundo "
        "de cor sólida; a marca continua protegida pelo titular.",
        "",
        f"## Imagens ({len(ok)} arquivos)",
        "",
        "| Arquivo | Origem | Presets que usam |",
        "|---|---|---|",
    ]
    for g in ok:
        out.append(f"| `{g.slug}.jpg` | {cell(g.origin)} | {cell('; '.join(sorted(g.presets)))} |")
    out += ["", "## Fontes fora da Steam", ""]
    for g in ok:
        if g.key.startswith("src:"):
            out.append(f"- `{g.slug}.jpg`: {g.url}")
    out += ["", "## Correspondências decididas na conferência", ""]
    out += ["| Preset | Decisão |", "|---|---|"]
    for d in sorted(decisions, key=lambda d: d.name):
        if d.nonstandard and d.name in entries:
            out.append(f"| {cell(d.name)} | {cell(d.how + ': ' + d.note)} |")
    out += ["", f"## Presets sem imagem ({len(missing)})", "", "| Preset | Motivo |", "|---|---|"]
    for d in sorted(missing, key=lambda d: d.name):
        reason = d.note if d.group is None else groups[d.group].error or "falha ao baixar"
        out.append(f"| {cell(d.name)} | {cell(reason)} |")
    out += [
        "",
        "Presets dos canais de mídia, auxiliar e chat também ficam sem imagem (descrevem o tipo de som, não um jogo).",
        "",
    ]
    DOC_PATH.write_text("\n".join(out), encoding="utf-8", newline="\n")


def verify(entries: dict[str, str]) -> int:
    total = 0
    for rel in sorted(set(entries.values())):
        path = ROOT / "assets" / rel
        with Image.open(path) as img:
            img.load()
            if img.size != CARD or img.format != "JPEG":
                raise SystemExit(f"imagem inválida: {path} {img.format} {img.size}")
        total += path.stat().st_size
    if total > MAX_TOTAL_BYTES:
        raise SystemExit(f"assets/games passou de 25 MB: {total} bytes")
    return total


def load_presets(db: Path) -> list[tuple[str, str]]:
    con = sqlite3.connect(f"file:{db.as_posix()}?mode=ro", uri=True)
    try:
        rows = con.execute("SELECT name, game_ids FROM configs WHERE vad = 1 AND is_preset = 1 ORDER BY name").fetchall()
    finally:
        con.close()
    return rows


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--db", type=Path, default=DEFAULT_DB)
    args = parser.parse_args()
    http = Http()
    presets = load_presets(args.db)
    decisions = []
    for n, (name, ids) in enumerate(presets, 1):
        decisions.append(resolve(http, name, ids))
        if n % 25 == 0:
            print(f"resolvidos {n}/{len(presets)}", flush=True)
    groups = build_groups(decisions)
    fetch_all(http, groups)
    for old in GAMES_DIR.glob("*.jpg"):
        if old.stem not in {g.slug for g in groups.values()}:
            old.unlink()
    entries = {
        d.name: f"games/{groups[d.group].slug}.jpg"
        for d in decisions
        if d.group and (GAMES_DIR / f"{groups[d.group].slug}.jpg").exists()
    }
    total = verify(entries)
    write_toml(entries)
    write_doc(decisions, groups, entries)
    games = [d for d in decisions if not d.note.startswith("preset genérico")]
    print(f"presets (vad=1): {len(decisions)}; jogos: {len(games)}; com imagem: {len(entries)}; "
          f"sem imagem: {len(decisions) - len(entries)}; arquivos: {len(set(entries.values()))}; "
          f"bytes: {total}; requisições de rede: {http.requests}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
