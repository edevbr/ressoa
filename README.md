# Ressoa

Mixer de áudio por canais, leve, em Rust, que substitui o SteelSeries Sonar no Windows 11. Autor: Evandro.

Os apps continuam tocando em "SteelSeries Sonar - Gaming" e "SteelSeries Sonar - Chat" (e Media e Aux, se ligados). O Ressoa lê cada canal, aplica o EQ e o ChatMix, soma, corrige a deriva de relógio e toca no fone em modo exclusivo. O microfone físico é repassado ao "SteelSeries Sonar - Microphone", de onde Discord, jogos e outros apps já gravam. Do pacote da SteelSeries fica só o driver virtual.

## Por que modo exclusivo
Ao compartilhar a tela inteira, o Discord captura o áudio de todos os processos menos o dele. Qualquer outro processo que toque de novo as vozes da chamada em modo compartilhado (é o que acontece com o Sonar) faz quem assiste ouvir a própria voz. Stream exclusivo não passa pelo mixer do Windows e nenhuma captura por processo o enxerga. Detalhes e medições: `docs/roteiros/compartilhamento.md` e a spec (`§5.15`).

## Peças
| Executável | Papel |
|---|---|
| `ressoa.exe` | sem argumentos: supervisor que mantém o motor rodando e devolve o som aos dispositivos físicos se ele cair; `ressoa engine`: o motor; demais comandos: linha de comando (`ressoa ajuda`) |
| `ressoa-ui.exe` | interface em uma tela só, o caminho do som (Origem, Tratamento, Mistura e Destino) com a gaveta de detalhe embaixo: Equalizador, Presets (com a arte de cada jogo), Cadeia de voz do microfone, Fones e Apps por canal. Só existe enquanto a janela está aberta |
| `ressoa-bench.exe` | medições (latência, continuidade, compartilhamento de tela, sondagem da plataforma). Fora do produto |

Configuração: `%LOCALAPPDATA%\Ressoa\config.toml` (o motor relê ao salvar). Presets do usuário: `%LOCALAPPDATA%\Ressoa\presets.toml`. Log: `%LOCALAPPDATA%\Ressoa\engine.log`.

## Instalar no lugar do Sonar
Requisitos: SteelSeries GG com o Sonar instalado (o Ressoa usa o driver de áudio virtual dele). Não precisa de Python nem de administrador.

Rode o `Ressoa-Instalador-<versão>.exe` (gerado por `scripts\gerar-instalador.ps1`) ou, com o `ressoa.exe` em mãos, `ressoa install`. Os dois fazem o mesmo, nesta ordem:
1. Confere o driver virtual do Sonar. Sem ele, para antes de copiar qualquer coisa e diz o que instalar: o SteelSeries GG (steelseries.com/gg), abrindo o Sonar uma vez.
2. Para o Ressoa e a interface, se estiverem rodando (numa atualização).
3. Troca o Sonar: desliga o Sonar nas configurações do GG, fecha o GG, tira o início automático do GG e zera a redireção do APO do Sonar. Guarda o estado original em `%LOCALAPPDATA%\Ressoa\backup-sonar.json`, só na primeira troca; repetir é seguro.
4. Copia para `%LOCALAPPDATA%\Programs\Ressoa`, inicia com o Windows (HKCU Run), cria os atalhos "Ressoa" e "Restaurar som" no menu Iniciar e registra o Ressoa em "Aplicativos instalados" do Windows.

## Voltar ao Sonar
Desinstale o Ressoa em "Aplicativos instalados" do Windows (ou rode `ressoa uninstall`): para o Ressoa, devolve tudo o que a troca mudou a partir do backup (redireção do APO, início automático e Sonar ativado no GG), abre o GG e remove os arquivos e a entrada. O inicializador do GG roda elevado e fica residente; se o GG não abrir sozinho em 30 segundos, reinicie o Windows (ou saia e entre de novo) para o GG e o Sonar voltarem como antes.

Sem som e com pressa: atalho "Restaurar som" (`ressoa restore-defaults`) devolve os padrões do Windows aos dispositivos físicos, com o motor parado ou não.

## Fone em uso e nomes no Windows
Com a saída exclusiva, nenhum outro app abre o fone que o Ressoa segura. Se o padrão do Windows (qualquer papel) passar a ser esse fone, ou o microfone físico que o Ressoa lê, o motor devolve o padrão ao endpoint virtual em até 1 s (Console e Multimídia para o Jogo, Comunicações para o Chat, captura para o Microphone) e registra a causa no `engine.log`.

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
- Contratos entre os módulos: `docs/contratos.md`. Spec: `C:\Users\Evandro\sonar-re\docs\spec-sonar-rs.md`.

## Licença
Apache-2.0 (`LICENSE`). Quem redistribuir o Ressoa, modificado ou não, tem que manter o aviso de crédito do arquivo `NOTICE`: o Ressoa foi criado por Evandro Fonseca Junior. Créditos de terceiros (fontes Barlow, HRTF do MIT KEMAR) em `NOTICE` e `docs/creditos.md`.

## Code signing policy
Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Autores e revisores (committers and reviewers): [Evandro Fonseca Junior (@edevbr)](https://github.com/edevbr)
- Aprovadores (approvers): [Evandro Fonseca Junior (@edevbr)](https://github.com/edevbr)

Os executáveis e o instalador assinados saem só do build automático do GitHub Actions (`.github/workflows/build.yml`) a partir deste repositório, e cada versão é aprovada à mão antes da assinatura.

Privacidade: o Ressoa não coleta nem envia dados pessoais e não tem telemetria. As únicas conexões de rede são o aviso de versão nova (`https://ressoa.evandro.dev.br/atualizacao.json`), o download do instalador de uma versão nova (releases deste repositório no GitHub) e as capas dos jogos no seletor de presets (servidor de imagens e API pública da loja da Steam, sujeitos à política de privacidade da Valve).
