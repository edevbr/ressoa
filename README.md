# Ressoa

Mixer de áudio por canais, leve, em Rust, que substitui o SteelSeries Sonar no Windows 11. Autor: Evandro.

Os apps continuam tocando em "SteelSeries Sonar - Gaming" e "SteelSeries Sonar - Chat" (e Media e Aux, se ligados). O Ressoa lê cada canal, aplica o EQ e o ChatMix, soma, corrige a deriva de relógio e toca no fone em modo exclusivo. O microfone físico é repassado ao "SteelSeries Sonar - Microphone", de onde Discord, jogos e outros apps já gravam. Do pacote da SteelSeries fica só o driver virtual.

## Por que modo exclusivo
Ao compartilhar a tela inteira, o Discord captura o áudio de todos os processos menos o dele. Qualquer outro processo que toque de novo as vozes da chamada em modo compartilhado (é o que acontece com o Sonar) faz quem assiste ouvir a própria voz. Stream exclusivo não passa pelo mixer do Windows e nenhuma captura por processo o enxerga. Detalhes e medições: `docs/roteiros/compartilhamento.md` e a spec (`§5.15`).

## Peças
| Executável | Papel |
|---|---|
| `ressoa.exe` | sem argumentos: supervisor que mantém o motor rodando e devolve o som aos dispositivos físicos se ele cair; `ressoa engine`: o motor; demais comandos: linha de comando (`ressoa ajuda`) |
| `ressoa-ui.exe` | interface: Mixer, Equalizador, Presets (com a arte de cada jogo), Dispositivos e Estado. Só existe enquanto a janela está aberta |
| `ressoa-bench.exe` | medições (latência, continuidade, compartilhamento de tela, sondagem da plataforma). Fora do produto |

Configuração: `%LOCALAPPDATA%\Ressoa\config.toml` (o motor relê ao salvar). Presets do usuário: `%LOCALAPPDATA%\Ressoa\presets.toml`. Log: `%LOCALAPPDATA%\Ressoa\engine.log`.

## Instalar no lugar do Sonar
1. `powershell -ExecutionPolicy Bypass -File scripts\trocar-sonar.ps1`: desliga o Sonar nas configurações do GG, fecha o GG, tira o início automático do GG e zera a redireção do APO do Sonar. Guarda o estado original em `%LOCALAPPDATA%\Ressoa\backup-sonar.json`.
2. `ressoa install`: copia para `%LOCALAPPDATA%\Programs\Ressoa`, inicia com o Windows (HKCU Run, sem administrador) e cria os atalhos "Ressoa" e "Restaurar som" no menu Iniciar.

## Voltar ao Sonar
`powershell -ExecutionPolicy Bypass -File scripts\trocar-sonar.ps1 -Desfazer`: desinstala o Ressoa e devolve tudo o que o passo 1 mudou. O inicializador do GG roda elevado e fica residente; se o GG não abrir sozinho em 30 segundos, reinicie o Windows (ou saia e entre de novo) para o GG e o Sonar voltarem como antes.

Sem som e com pressa: atalho "Restaurar som" (`ressoa restore-defaults`) devolve os padrões do Windows aos dispositivos físicos, com o motor parado ou não.

## Desenvolvimento
- `cargo build --release` (a pasta de build fica em `C:\Users\Evandro\omplice-build\target-ressoa`, ver `.cargo/config.toml`).
- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Complexidade ciclomática no máximo 10 por função: `cargo run -p cyclomatic -- --max 10 crates`.
- Contratos entre os módulos: `docs/contratos.md`. Spec: `C:\Users\Evandro\sonar-re\docs\spec-sonar-rs.md`.
