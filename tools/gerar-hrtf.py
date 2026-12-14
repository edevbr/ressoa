#!/usr/bin/env python3
"""Gera os dados de HRTF embutidos no Ressoa (`crates/ressoa-dsp/data/hrtf-<taxa>.bin`).

Fonte: MIT KEMAR (Gardner e Martin, MIT Media Lab, 1994), conjunto `diffuse` (equalizado pelo campo difuso,
o indicado para fones), 128 pontos a 44,1 kHz, em `assets/hrtf/diffuse.zip`. Só biblioteca padrão do Python 3.
Saída idêntica a cada execução (nenhum passo usa acaso).

Passos, nesta ordem, para cada ângulo de elevação 0° do ITU-R BS.775 (e os que o Windows pode usar):
  1. lê o par de orelhas (as medidas existem só para o lado direito, 0° a 180°; o esquerdo é o espelho);
  2. compensa a queda de graves do alto-falante da medição (shelf de +9,5 dB, 130 Hz, Q 0,6; ajustado para
     deixar a média das respostas em 30..800 Hz dentro de ±0,7 dB);
  3. reamostra para a taxa do motor (sinc com janela Blackman-Harris, 24 amostras de cada lado);
  4. corta o atraso inicial comum a todas as respostas (só o excesso: o atraso entre as orelhas fica);
  5. normaliza cada ângulo para energia total 1 somando as duas orelhas (ruído branco em um alto-falante
     virtual sai com a mesma potência do estéreo) e afina o fim com meio cosseno;
  6. grava `HRIR`, taxa (u32), taps (u16), n (u16), n ângulos (i16) e, por ângulo, orelha esquerda e direita
     em f32 little-endian. Ângulo positivo = à direita; 0° e 180° têm as duas orelhas iguais.

Uso: python tools/gerar-hrtf.py [--taxas 48000[,44100,96000]]
"""
import argparse
import io
import math
import struct
import sys
import wave
import zipfile
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
ZIP = RAIZ / "assets" / "hrtf" / "diffuse.zip"
SAIDA = RAIZ / "crates" / "ressoa-dsp" / "data"
TAXA_ORIGEM = 44_100
ANGULOS = [0, 15, 30, 110, 150, 180]
SHELF = (130.0, 9.5, 0.6)  # f0 Hz, ganho dB, Q direto (RBJ com Q, como o EQ do motor)
CAUDA_SHELF = 48  # amostras (a 44,1 kHz) acrescentadas para a cauda do shelf
LARGURA_SINC = 24
AFINAR = 24  # amostras finais com meio cosseno


def ler_par(arquivos, angulo):
    """(esquerda, direita) em ponto flutuante de [-1, 1)."""
    w = wave.open(io.BytesIO(arquivos.read(f"elev0/H0e{angulo:03d}a.wav")))
    assert w.getframerate() == TAXA_ORIGEM and w.getnchannels() == 2 and w.getsampwidth() == 2
    n = w.getnframes()
    s = struct.unpack(f"<{2 * n}h", w.readframes(n))
    return [x / 32768 for x in s[0::2]], [x / 32768 for x in s[1::2]]


def shelf_coefs(f0, ganho_db, q, fs):
    a = 10 ** (ganho_db / 40)
    w0 = 2 * math.pi * f0 / fs
    c, s = math.cos(w0), math.sin(w0)
    t = 2 * math.sqrt(a) * s / (2 * q)
    b = [
        a * ((a + 1) - (a - 1) * c + t),
        2 * a * ((a - 1) - (a + 1) * c),
        a * ((a + 1) - (a - 1) * c - t),
    ]
    d = [(a + 1) + (a - 1) * c + t, -2 * ((a - 1) + (a + 1) * c), (a + 1) + (a - 1) * c - t]
    return [x / d[0] for x in b], [x / d[0] for x in d[1:]]


def aplicar_shelf(h):
    b, a = shelf_coefs(*SHELF, TAXA_ORIGEM)
    x = h + [0.0] * CAUDA_SHELF
    y, x1, x2, y1, y2 = [], 0.0, 0.0, 0.0, 0.0
    for v in x:
        o = b[0] * v + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2
        y.append(o)
        x2, x1, y2, y1 = x1, v, y1, o
    return y


def sinc(x):
    return 1.0 if x == 0 else math.sin(math.pi * x) / (math.pi * x)


def blackman_harris(t):
    """Janela de -1 a 1 (zero fora)."""
    if abs(t) >= 1:
        return 0.0
    p = math.pi * (t + 1)
    return 0.35875 - 0.48829 * math.cos(p) + 0.14128 * math.cos(2 * p) - 0.01168 * math.cos(3 * p)


def reamostrar(h, taxa):
    if taxa == TAXA_ORIGEM:
        return list(h)
    passo = TAXA_ORIGEM / taxa
    n_saida = math.ceil(len(h) * taxa / TAXA_ORIGEM)
    # Com a taxa de destino mais baixa que a de origem o corte é o Nyquist do destino.
    corte = min(1.0, taxa / TAXA_ORIGEM)
    saida = []
    for m in range(n_saida):
        t = m * passo
        centro = round(t)
        acc = 0.0
        for n in range(centro - LARGURA_SINC, centro + LARGURA_SINC + 1):
            if 0 <= n < len(h):
                d = t - n
                acc += h[n] * corte * sinc(d * corte) * blackman_harris(d / LARGURA_SINC)
        saida.append(acc)
    return saida


def primeiro_acima(h, limite):
    return next((i for i, v in enumerate(h) if abs(v) >= limite), len(h))


def preparar(taxa):
    with zipfile.ZipFile(ZIP) as z:
        pares = {a: ler_par(z, a) for a in ANGULOS}
    for a in (0, 180):  # no plano mediano as duas orelhas são iguais: força a simetria exata
        media = [(l + r) / 2 for l, r in zip(*pares[a])]
        pares[a] = (media, list(media))
    pares = {a: tuple(reamostrar(aplicar_shelf(h), taxa) for h in lr) for a, lr in pares.items()}
    pico = max(abs(v) for lr in pares.values() for h in lr for v in h)
    corte = max(0, min(primeiro_acima(h, 0.02 * pico) for lr in pares.values() for h in lr) - 1)
    taps = max(len(h) for lr in pares.values() for h in lr) - corte
    taps += -taps % 8  # múltiplo de 8 (cabe em partições inteiras)
    saida = {}
    for a, lr in pares.items():
        lr = [(h[corte:] + [0.0] * taps)[:taps] for h in lr]
        for h in lr:
            for i in range(AFINAR):
                h[taps - AFINAR + i] *= 0.5 * (1 + math.cos(math.pi * (i + 1) / (AFINAR + 1)))
        energia = sum(v * v for h in lr for v in h)
        saida[a] = [[v / math.sqrt(energia) for v in h] for h in lr]
    return taps, corte, saida


def gravar(taxa):
    taps, corte, h = preparar(taxa)
    dados = b"HRIR" + struct.pack("<IHH", taxa, taps, len(h))
    dados += struct.pack(f"<{len(h)}h", *h)
    for a in h:
        for orelha in h[a]:
            dados += struct.pack(f"<{taps}f", *orelha)
    SAIDA.mkdir(parents=True, exist_ok=True)
    destino = SAIDA / f"hrtf-{taxa}.bin"
    destino.write_bytes(dados)
    print(f"{destino.relative_to(RAIZ)}: {len(dados)} bytes, {taps} taps, corte inicial de {corte} amostras")


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--taxas", default="48000", help="taxas de amostragem separadas por vírgula")
    for t in (int(x) for x in p.parse_args().taxas.split(",")):
        gravar(t)
    return 0


if __name__ == "__main__":
    sys.exit(main())
