# Ressoa

Mixer de áudio por canais, leve, em Rust, para o Windows 11, com o próprio driver de áudio virtual. Autor: Evandro.

Os apps tocam nos dispositivos do Ressoa: "Ressoa Jogo" (7.1), "Ressoa Chat" e, se ligados, "Ressoa Mídia" e "Ressoa Aux". O Ressoa lê cada canal, aplica o EQ e o ChatMix, soma, corrige a deriva de relógio e toca no fone em modo exclusivo. O microfone físico é tratado e entregue ao "Ressoa Microfone", de onde Discord, jogos e outros apps já gravam. Tudo isso vem do driver `RessoaAudio` (pasta `driver/`): o Ressoa não depende de outro programa de áudio nem de outro driver.

## Por que modo exclusivo
Ao compartilhar a tela inteira, o Discord captura o áudio de todos os processos menos o dele. Qualquer outro processo que toque de novo as vozes da chamada em modo compartilhado (é o que faz um mixer comum que devolve o som ao fone) faz quem assiste ouvir a própria voz. Stream exclusivo não passa pelo mixer do Windows e nenhuma captura por processo o enxerga. Detalhes e medições: `docs/roteiros/compartilhamento.md` e a spec (`§5.15`).

## Peças
| Executável | Papel |
|---|---|
| `ressoa.exe` | sem argumentos: supervisor que mantém o motor rodando e devolve o som aos dispositivos físicos se ele cair; `ressoa engine`: o motor; demais comandos: linha de comando (`ressoa ajuda`) |
| `ressoa-ui.exe` | interface em uma tela só, o caminho do som (Origem, Tratamento, Mistura e Destino) com a gaveta de detalhe embaixo: Equalizador, Presets (com a arte de cada jogo), Cadeia de voz do microfone, Fones e Apps por canal. Só existe enquanto a janela está aberta |
| `ressoa-bench.exe` | medições (latência, continuidade, compartilhamento de tela, sondagem da plataforma). Fora do produto |

Configuração: `%LOCALAPPDATA%\Ressoa\config.toml` (o motor relê ao salvar). Presets do usuário: `%LOCALAPPDATA%\Ressoa\presets.toml`. Log: `%LOCALAPPDATA%\Ressoa\engine.log`.

## Requisitos
Só Windows 11 (64 bits). O Ressoa traz o próprio driver de áudio: o pacote fica em `driver\`, ao lado do `ressoa.exe`. Não precisa de Python, de outro mixer nem do driver de outro fabricante.

## Instalar
Rode o `Ressoa-Instalador-<versão>.exe` (gerado por `scripts\gerar-instalador.ps1`) ou, com o `ressoa.exe` e a pasta `driver\` em mãos, `ressoa install`. Os dois fazem o mesmo, nesta ordem:
1. Confere o driver do Ressoa (os dispositivos "Ressoa Jogo", "Ressoa Chat", "Ressoa Mídia", "Ressoa Aux" e "Ressoa Microfone"). Sem ele, roda `ressoa driver install`: o Windows pede a permissão de administrador uma vez, o pacote entra no repositório de drivers (`pnputil`) e o dispositivo `Root\RessoaAudio` é criado. Só essa etapa precisa de administrador; o resto da instalação roda sem.
2. Para o Ressoa e a interface, se estiverem rodando (numa atualização).
3. Copia para `%LOCALAPPDATA%\Programs\Ressoa` (inclusive `driver\`), inicia com o Windows (HKCU Run), cria os atalhos "Ressoa" e "Restaurar som" no menu Iniciar e registra o Ressoa em "Aplicativos instalados" do Windows.

`ressoa driver install` e `ressoa driver uninstall` também rodam sozinhos; repetir é seguro. Se o motor subir sem os dispositivos do driver, ele fica em "Motor com problema" com a causa no `engine.log` ("driver do Ressoa não encontrado"), e a interface mostra a mensagem com o botão "Instalar o driver do Ressoa", que roda `ressoa.exe driver install`. Assim que os dispositivos aparecem, o motor passa a rodar sozinho.

O Windows só carrega o driver com assinatura que ele aceite: o de produção sai assinado pela Microsoft (atestação). O de teste (`scripts\gerar-driver.ps1`) só roda na VM, em modo de teste. Detalhes do driver: `driver/README.md`; spec: `docs/specs/2026-12-14-driver-proprio.md`.

## Desinstalar
Desinstale o Ressoa em "Aplicativos instalados" do Windows (ou rode `ressoa uninstall`): para o Ressoa e a interface, devolve os padrões de áudio e os nomes originais, remove o driver (pede a permissão de administrador uma vez; sem driver instalado não pede nada), tira a inicialização com o Windows, os atalhos, os arquivos e a entrada.

Sem som e com pressa: atalho "Restaurar som" (`ressoa restore-defaults`) devolve os padrões do Windows aos dispositivos físicos, com o motor parado ou não.

## Fone em uso e nomes no Windows
Com a saída exclusiva, nenhum outro app abre o fone que o Ressoa segura. Se o padrão do Windows (qualquer papel) passar a ser esse fone, ou o microfone físico que o Ressoa lê, o motor devolve o padrão ao endpoint virtual em até 1 s (Console e Multimídia para o Jogo, Comunicações para o Chat, captura para o Microfone) e registra a causa no `engine.log`.

Os endpoints virtuais aparecem como `Ressoa: <fone>` (Jogo), `Ressoa Chat: <fone>`, `Ressoa Mídia: <fone>`, `Ressoa Aux: <fone>` e `Ressoa: <microfone>` (o Windows mantém o nome do driver entre parênteses). Os nomes originais ficam em `%LOCALAPPDATA%\Ressoa\state.toml` e voltam com `ressoa restore-defaults`, `ressoa uninstall` ou ao fechar o motor.

## Apps por canal
A gaveta "Apps por canal" (abre pelo "Tocando:" de um canal na Origem ou pelo atalho da faixa de baixo) lista os programas com som no Ressoa e deixa escolher em qual canal cada um toca: Jogo, Chat, Mídia ou Aux. O equalizador do canal passa a valer para o programa. "Padrão" tira o programa da lista e o devolve ao padrão do Windows (o Jogo).

A escolha fica em `[apps]` do `config.toml` (nome do programa sem `.exe` e o canal: `game`, `chat`, `media` ou `aux`) e é aplicada pela mesma chamada do Mixer de volume do Windows 11 (`Windows.Media.Internal.AudioPolicyConfig`, não documentada, a mesma que o EarTrumpet usa). O Windows guarda a escolha por programa e a segue nas próximas aberturas. Com a janela aberta, o Ressoa reaplica a escolha a quem aparecer tocando em outro canal, uma vez por processo. Um programa que não reabre o som quando o padrão muda só troca de canal na próxima vez que abrir o áudio. Se o Windows mudar essa interface, a gaveta mostra o erro e o resto do Ressoa segue igual.

## Som espacial (7.1 virtual e Super Stereo)
Para fone. Os dois vêm desligados e o motor aplica a mudança ao salvar a configuração, sem reiniciar:
- `ressoa set output.spatial.surround true`: o canal Jogo (7.1) sai binaural, com oito alto-falantes virtuais (centro 0°, frente ±30°, laterais ±110°, traseiros ±150°, LFE filtrada somada ao centro) e uma sala curta de reflexões iniciais para o som sair de dentro da cabeça.
- `ressoa set output.spatial.super_stereo true`: o som estéreo (Chat, Mídia, Aux e o Jogo que não for 7.1) sai em dois alto-falantes virtuais a ±30°, com a mesma sala.

Desligado não custa nada. Ligado soma 1,33 ms de atraso (o 7.1, medido, 1,6 ms até o pico) e fica em torno de 0,25 % de um núcleo (`ressoa-bench dspbench`).

HRTF: **MIT KEMAR**, Gardner e Martin, MIT Media Lab, 1994 (uso livre citando os autores). Tratamento e créditos em `docs/creditos.md`; os dados embutidos saem de `tools/gerar-hrtf.py`.

## Microfone: cadeia de voz e presets
O microfone de passagem tem a cadeia de voz do Blue VO!CE do G HUB, com os mesmos nomes e unidades (`[input.voice]` do `config.toml`): ganho de entrada, passa-alta, de-popper, redução de ruído, noise gate, compressor, EQ de 3 bandas, de-esser e limitador.
- `ressoa mic-preset`: lista os presets (com autor e origem); `ressoa mic-preset <nome>` aplica um (aceita um trecho único do nome) e liga a cadeia; `ressoa set input.voice.enabled false` desliga.
- `ressoa mic-preset importar-ghub`: traz para o `presets.toml` do usuário os presets de Blue VO!CE do G HUB instalado (`%LOCALAPPDATA%\LGHUB\settings.db`, aberto só para leitura), inclusive os baixados do catálogo do G HUB.
- Embutidos: 12 de fábrica do G HUB, 1 do perfil local e 13 da comunidade (`assets/mic-presets/`; da comunidade só os confirmados, e o que a fonte não diz vem do "Broadcaster 1": cada preset guarda a origem de cada valor em `proveniencia`).

Desligada não custa nada. Ligada com todas as etapas custa em torno de 0,24 % de um núcleo e soma 2,67 ms de atraso, só da redução de ruído (`ressoa-bench dspbench`). Mudar a cadeia reabre o relé do microfone (um corte curto).

## Desenvolvimento
- Todo desenvolvimento termina no `main`, e o que está no `main` é o que fica instalado: depois de juntar, `powershell -ExecutionPolicy Bypass -File scripts\instalar.ps1` gera o release e instala em segundo plano (regras completas em `AGENTS.md`).
- `cargo build --release` (a pasta de build fica em `C:\Users\Evandro\omplice-build\target-ressoa`, ver `.cargo/config.toml`).
- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Complexidade ciclomática no máximo 10 por função: `cargo run -p cyclomatic -- --max 10 crates`.
- Contratos entre os módulos: `docs/contratos.md`. Specs do projeto: `docs/specs/`. O driver de áudio tem build próprio (`scripts\gerar-driver.ps1`) e nunca se instala no PC de uso antes de passar na VM.
