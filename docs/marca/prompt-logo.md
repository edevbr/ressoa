# Logo do Ressoa: brief e prompt

Autor: Evandro. Objetivo: uma marca bonita, minimalista e duradoura que valorize o aplicativo, usada como ícone do app no Windows (16 a 256 px), na barra da janela e no topo da interface.

## Regras que o prompt aplica (e de onde vêm)
| Regra | Fonte |
|---|---|
| A logo identifica, não descreve; é bandeira e assinatura, não ilustração | Paul Rand, "Logos, Flags, and Escutcheons" (AIGA, 1991) |
| Distinção, visibilidade, usabilidade, memorabilidade, universalidade, durabilidade, atemporalidade; tem de funcionar numa cor só e em tamanhos minúsculos | Paul Rand, idem |
| Adequada, memorável e simples na forma; o conceito tem de ser claro | Sagi Haviv, Chermayeff & Geismar & Haviv |
| Uma metáfora só (no máximo duas), formas simples, sem texto no ícone, silhueta distinta e legível pequena, grade de 48 px com cantos levemente arredondados, gradientes mínimos, contraste nos temas claro e escuro | Microsoft, "Design guidelines for Windows app icons" |
| Simplicidade; nada de detalhe fino que some em tamanho pequeno | Apple, Human Interface Guidelines, "App icons" |
| Grade como guia, ajuste final a olho: overshoot de formas redondas, versão clara sobre escuro levemente mais fina (irradiação) | Ian Paget, "Optical corrections"; Tobias Frere-Jones, "Typeface Mechanics" |
| Gestalt: figura e fundo, fechamento, continuidade; desenhar também o espaço vazio | Gestalt aplicada a marcas (WWF, FedEx) |

## Conceito
"Ressoa" é ressoar. O aplicativo junta vários canais de som (Jogo, Chat, Mídia, Aux) numa saída só, limpa, no fone. O símbolo mais puro da ressonância é o **diapasão**: duas hastes que vibram juntas e se unem numa só. Isso é exatamente o produto (duas fontes que viram um som), é raro em apps de áudio (que usam ondas e fones de ouvido) e cabe numa silhueta de poucas formas.

Direções para gerar (o prompt pede as três, uma imagem por direção):
1. **Diapasão monolinha**: um diapasão em traço único de espessura constante, as duas hastes paralelas unidas por uma curva em U, a haste central curta; dentro da curva, o espaço negativo sugere discretamente um "R" ou uma onda. Principal.
2. **Ressonância por figura e fundo**: dois arcos espessos e simétricos que, juntos, formam um círculo aberto; o vão entre eles desenha uma haste vertical (o ponto onde os sons se encontram).
3. **Fader e eco**: a tampa de um fader (retângulo de cantos suaves) com um único anel concêntrico ao redor, como um som que se expande a partir do controle.

## Cor e forma
- Paleta do app: grafite #1F2226 (fundo), giz quente #ECE8E0 (símbolo). Versão em cor: uma única cor de destaque, verde #66C59E (cor do canal Jogo) ou azul #74A8E8, nunca mais de duas cores.
- Ícone do app: símbolo em giz sobre quadrado de cantos arredondados grafite (raio ~22% do lado), símbolo ocupando ~62% do quadrado, centrado opticamente.
- Proibido: gradientes chamativos, brilho, neon, vidro, 3D, sombra projetada, texturas, letras ou palavras, ondas sonoras genéricas, fones de ouvido, microfone, notas musicais.

## Prompt (enviar em inglês, o gerador entende melhor)

```
Design a minimalist, timeless app logo mark for "Ressoa", a premium audio mixer app for Windows (the name means "it resonates" in Portuguese). The app merges several sound channels (game, voice chat, media) into one clean output in the user's headphones.

Concept: [CONCEITO DA DIREÇÃO]

Execution, like a mark from Chermayeff & Geismar & Haviv or Paul Rand: geometric, built on a 48-unit grid, very few shapes, consistent stroke weight, generous negative space, a distinctive silhouette that stays legible at 16 pixels and works in a single flat color. Optical corrections: round forms slightly overshoot, curves are smooth and confident, perfectly balanced and centered optically.

Presentation: the symbol in warm chalk off-white (#ECE8E0) centered on a dark graphite (#1F2226) rounded-square app icon tile with softly rounded corners (corner radius about 22% of the side), the symbol filling about 62% of the tile, flat vector style, orthographic front view, no perspective. Square 1024x1024 image, the tile centered on a plain neutral mid-grey background (#8A8D91) with ample margin.

Strictly avoid: any text, letters or words; generic sound waves; headphones; microphones; music notes; gradients; glow; neon; glass; 3D; bevels; drop shadows; textures; outlines around the tile; mockups; extra decorative elements. Flat, crisp, professional, vector-clean.
```

Conceitos por direção (substituem `[CONCEITO DA DIREÇÃO]`):
1. `A single-line tuning fork: one continuous stroke of constant width forming two parallel tines joined by a U-shaped bend, with a short central stem below. The tuning fork is the purest symbol of resonance; its two tines are two sounds becoming one. Inside the bend, the negative space subtly suggests the letter R or a single wave, discovered only on a second look.`
2. `Figure-ground resonance: two thick, mirror-symmetric arcs that together almost close a circle; the narrow vertical gap between them reads as the point where two sounds meet and become one. Bold, balanced, unmistakable.`
3. `A mixing-console fader cap (a softly rounded vertical rectangle with a thin horizontal center line) surrounded by a single thin concentric ring, as if the sound expands outward from the control. Calm and precise.`

Depois de escolhida a direção: refinar só ela (variações de espessura e proporção), gerar a versão em cor única (símbolo verde #66C59E ou azul #74A8E8 sobre grafite) e a versão monocromática (símbolo preto sobre branco), conferir legibilidade em 16, 24, 32 e 48 px.
