#!/usr/bin/env python3
"""Exporta os ids de jogo dos presets do Sonar para tests/data/game_ids.json.

A API do Sonar (configs.json) não traz game_ids; eles ficam só no banco local do Sonar
(tabela `configs`, coluna `game_ids`, texto separado por vírgula; vad 1 = canal Jogo).
O banco é aberto somente leitura. Saída: {"Nome do Preset": ["7_valorant", ...]}.
O exemplo `gen_presets` (crates/ressoa-config/examples) lê esse arquivo.

Uso: python scripts/export_game_ids.py [--db CAMINHO] [--out CAMINHO]
Autor: Evandro
"""
import argparse
import json
import sqlite3
import sys
from pathlib import Path

DEFAULT_DB = Path(r"C:\Users\Evandro\sonar-re\runtime\database.db")
DEFAULT_OUT = Path(__file__).resolve().parent.parent / "tests" / "data" / "game_ids.json"
VAD_GAME = 1


def split_ids(raw: str) -> list[str]:
    """Separa por vírgula, tira espaços e duplicatas, mantém a ordem."""
    seen: dict[str, None] = {}
    for part in raw.split(","):
        part = part.strip()
        if part:
            seen.setdefault(part)
    return list(seen)


def export(db_path: Path) -> dict[str, list[str]]:
    uri = f"file:{db_path.as_posix()}?mode=ro"
    with sqlite3.connect(uri, uri=True) as db:
        rows = db.execute(
            "SELECT name, game_ids FROM configs WHERE vad = ? AND is_preset = 1", (VAD_GAME,)
        ).fetchall()
    result = {name: ids for name, raw in rows if (ids := split_ids(raw))}
    return dict(sorted(result.items()))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--db", type=Path, default=DEFAULT_DB)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args()
    result = export(args.db)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    total = sum(len(v) for v in result.values())
    print(f"{len(result)} presets com game_ids, {total} ids, gravado em {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
