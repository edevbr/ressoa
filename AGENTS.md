# Regras do repositório Ressoa (para pessoas e agentes)

- Todo desenvolvimento termina no `main`. Trabalho em branch ou worktree separado é juntado no `main` assim que estiver verde; nada fica instalado a partir de outra branch.
- Depois de juntar no `main`: `powershell -ExecutionPolicy Bypass -File scripts\instalar.ps1`. Ele recusa outra branch e mudança sem commit, gera o release, troca os executáveis instalados e sobe o motor em segundo plano.
- Nunca instalar um build de branch por cima do instalado: isso apaga o que está no `main` (já aconteceu em 2026-12-14 e o redesign sumiu da versão instalada).
- Nunca abrir a interface por cima da tela do Evandro em testes: abrir sem ativar e atrás das outras janelas (`ressoa-ui --sem-foco --gaveta equalizador|presets|voz|fones`, processo criado com SW_SHOWNOACTIVATE e janela em HWND_BOTTOM), capturar pela janela e fechar.
- Não parar o motor real em testes (`ressoa stop`, botão de desligar, supervisor de teste): o microfone virtual fica mudo enquanto o motor está parado.
- Gates antes do commit: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo run -p cyclomatic --release -- --max 10 crates tools`, `cargo deny check bans licenses sources`.
