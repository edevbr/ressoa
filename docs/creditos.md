# Créditos

Autor do Ressoa: Evandro. As capas dos jogos não vêm com o Ressoa: a interface baixa da Steam a imagem de cabeçalho
(`header.jpg`) do jogo quando o seletor de presets abre e a guarda em `%LOCALAPPDATA%\Ressoa\capas`. As artes e os
nomes dos jogos são marcas e obras de seus respectivos donos e editoras.

## HRTF do 7.1 virtual e do Super Stereo (MIT KEMAR)
As respostas ao impulso da cabeça usadas em `output.spatial.surround` e `output.spatial.super_stereo` vêm da
medição **MIT KEMAR**:

> Bill Gardner e Keith Martin, *HRTF Measurements of a KEMAR Dummy-Head Microphone*, MIT Media Lab Perceptual
> Computing, Technical Report #280, 1994. https://sound.media.mit.edu/resources/KEMAR.html

A medição é de uso livre, inclusive comercial, desde que os autores sejam citados: é o que este arquivo e o
`README.md` fazem. O conjunto usado é o `diffuse` (128 pontos a 44,1 kHz, equalizado pelo campo difuso, indicado
para fones), guardado em `assets/hrtf/diffuse.zip` (o `compact.zip` fica ao lado para comparação).

Do conjunto original o Ressoa usa só a elevação 0° e os azimutes 0°, 15°, 30°, 110°, 150° e 180° (lado direito;
o esquerdo é o espelho). Tratamento aplicado por `tools/gerar-hrtf.py`, que gera
`crates/ressoa-dsp/data/hrtf-48000.bin` de forma reprodutível (mesmo resultado a cada execução):

1. compensação dos graves (shelf de +9,5 dB em 130 Hz): a medição perde de 7 a 10 dB abaixo de 100 Hz por
   limitação do alto-falante usado;
2. reamostragem de 44,1 para 48 kHz (a taxa do motor; é a única embutida);
3. normalização de cada ângulo para energia total 1 somando as duas orelhas, para um alto-falante virtual soar
   com a mesma potência do mesmo canal em estéreo.

As posições dos alto-falantes virtuais seguem a ITU-R BS.775: centro 0°, frente ±30°, laterais ±110°,
traseiros ±150°.
