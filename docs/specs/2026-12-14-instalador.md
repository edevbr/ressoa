# Instalador do Ressoa
**Autor:** Evandro · **Data:** 2026-12-14 · **Porte:** médio · **Status:** concluída; a troca do Sonar (CA2, CA3) foi substituída pelo driver próprio em `docs/specs/2026-12-14-driver-proprio.md`

## 1. Objetivo
Um arquivo `Ressoa-Instalador-<versão>.exe` que um amigo baixa pelo Discord e instala com dois cliques, sem Python, sem PowerShell e sem administrador. Hoje a instalação pede o `trocar-sonar.ps1` (que exige Python 3) e o `ressoa install` na linha de comando.

## 2. Escopo
- Dentro:
  - A troca do Sonar passa do `scripts/trocar-sonar.ps1` para o `ressoa.exe` (Rust, `rusqlite` que já é dependência), com o mesmo backup (`%LOCALAPPDATA%\Ressoa\backup-sonar.json`, compatível com o que o script gravou).
  - `ressoa install` confere o driver virtual do Sonar, para o motor e a interface que estiverem rodando, troca o Sonar, copia, registra a inicialização, os atalhos e a entrada em "Aplicativos instalados".
  - `ressoa uninstall` desfaz a troca a partir do backup e remove a entrada.
  - Instalador NSIS (LZMA sólido, português do Brasil, sem administrador) e `scripts/gerar-instalador.ps1`.
- Fora: assinatura digital (o SmartScreen vai avisar), atualização automática, instalar o SteelSeries GG pelo usuário.

## 3. Critérios de aceite
- CA1: Num PC sem o driver virtual do Sonar, o instalador para antes de copiar qualquer coisa e diz o que instalar, com o link do SteelSeries GG. → teste da regra e da mensagem; neste Windows não há VM nem Sandbox (a VM de testes fica no Linux), então o caminho completo sem GG não é executado aqui.
- CA2: Num PC com o Sonar ativo, o instalador desliga o Sonar no GG, fecha o GG, tira o início automático do GG, zera a redireção do APO, guarda o backup, instala e liga o motor; o Ressoa aparece em "Aplicativos instalados". → execução real neste PC (já trocado: a troca é idempotente) + `ressoa status`.
- CA3: Desinstalar por "Aplicativos instalados" devolve o Sonar como estava no backup (APO, início automático, Sonar ativo no GG) e apaga os arquivos. → testes da leitura do backup e da conversão dos caminhos; a execução real fica para a VM ou para o Evandro.
- CA4: O backup gravado pelo script antigo (UTF-8 com BOM, caminhos `Microsoft.PowerShell.Core\Registry::HKEY_LOCAL_MACHINE\...`) é lido pelo Rust. → teste com o conteúdo real.
- CA5: Instalador completo com as capas ≤ 10 MB (o Discord sem Nitro subiu para 20 MB em agosto de 2026, segundo várias fontes; o script avisa acima de 20 MB). → tamanho do arquivo gerado.
- CA6: Portões do `AGENTS.md` passam.

## 4. Contexto verificado
- `crates/ressoa/src/install.rs:45` (`install`) e `:76` (`uninstall`, com `finish-uninstall` em `%TEMP%`).
- `scripts/trocar-sonar.ps1:66` (`Stop-SonarAndGG`: `sub_apps.is_enabled=0` no `ggez.db`, espera o `SteelSeriesSonar` sair, WM_CLOSE na janela `steelseriesShutdownWindow` do `SteelSeriesGG`, espera sair), `:73-89` (troca), `:91-105` (desfazer).
- `crates/ressoa/src/ghub_import.rs:20`: padrão de abrir SQLite com `rusqlite`.
- Backup real deste PC: `%LOCALAPPDATA%\Ressoa\backup-sonar.json` (8 valores do APO, `shouldAutoStart` "true", `sonarEnabled` "1").

## 5. Desenho
- `crates/ressoa/src/sonar.rs`: `pub fn switch() -> Result<(), String>` e `pub fn restore() -> Result<(), String>` (sem backup: nada a fazer), `pub fn driver_present() -> bool`.
- Entrada em `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Ressoa`: `DisplayName` "Ressoa", `DisplayIcon` `ressoa-ui.exe`, `Publisher` "Evandro", `DisplayVersion`, `InstallLocation`, `UninstallString` `"...\ressoa.exe" uninstall`, `NoModify` e `NoRepair` = 1, `EstimatedSize`.
- NSIS: extrai a carga em `$PLUGINSDIR`, roda `ressoa.exe install` de lá (reaproveita a cópia que já existe), liga o motor e oferece abrir o Ressoa no fim. O NSIS não tem desinstalador próprio: a entrada do Windows chama `ressoa uninstall`.

## 6. Restrições, riscos, suposições
- Nunca rodar `ressoa uninstall` nem `sonar::restore()` de verdade neste PC: devolveria o Sonar no lugar do Ressoa.
- Risco: o GG muda o esquema do banco; a troca falha com mensagem clara e não instala pela metade (troca antes de copiar).
- S1: as chaves do APO em HKLM aceitam escrita do usuário (o script sempre rodou sem administrador).

## 7. Microtasks
### T1 · troca do Sonar em Rust e entrada do Windows · N3 [P]
- Serve: CA1 a CA4. Arquivos: `crates/ressoa/src/sonar.rs` (novo), `install.rs`, `main.rs`/`cli.rs` se precisar, `README.md`; remover `scripts/trocar-sonar.ps1`.
- [x] feito
### T2 · instalador NSIS e script de geração · N2 [P]
- Serve: CA1, CA2, CA5. Arquivos: `installer/ressoa.nsi`, `scripts/gerar-instalador.ps1`.
- [x] feito
### CP1 · após T1 e T2 · N0
- Portões, gerar o instalador, instalar neste PC pelo instalador, `ressoa status`, conferir a entrada em "Aplicativos instalados".

## 8. Registro
- 2026-12-14: NSIS 3.13 portátil em `%USERPROFILE%\omplice-build\tools\nsis-3.13` (SHA-1 db14f8af..., o mesmo do manifesto do Scoop). Primeira compilação com as capas: 9,97 MB, 31 KB abaixo do limite do Discord sem Nitro.
