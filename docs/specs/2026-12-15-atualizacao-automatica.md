# Atualização automática do Ressoa (app e site)
**Autor:** Evandro · **Data:** 2026-12-15 · **Porte:** grande · **Status:** concluída

## 1. Objetivo
Quem usa o Ressoa fica sabendo de versão nova sem abrir nada, atualiza com um clique, e em caso crítico o Evandro publica uma versão obrigatória que trava a tela até atualizar. O site mostra a versão atual, o histórico e o aviso de atualização crítica.

## 2. Escopo
- Dentro: versão real embutida nos executáveis; checagem pelo motor (ao ligar e a cada 6 h); notificação do Windows; aviso na interface com "Atualizar" (baixa, confere, instala e reabre); tela bloqueada na obrigatória (o motor abre a tela sozinho); script `publicar-versao.ps1` (com `-Obrigatoria`); manifesto assinado servido pelo site; site com botão de download da versão atual, página Versões e aviso crítico.
- Fora: atualização do driver próprio (branch `driver-proprio`); assinatura Authenticode do instalador (WHCP/SignPath, trabalho à parte); atualização em segundo plano sem a pessoa ver (só a obrigatória trava, e mesmo ela pede o clique); canais beta.

## 3. Critérios de aceite
- CA1: `ressoa --version` e o rodapé da interface mostram a mesma versão `aaaa.mm.dd.n` do instalador gerado do mesmo commit → `ressoa --version` e captura da janela.
- CA2: manifesto com assinatura errada, URL fora de `https://github.com/edevbr/ressoa/releases/download/`, versão menor ou igual à instalada, ou SHA-256 diferente do arquivo baixado é recusado e nada é executado → testes unitários de `atualizacao` com casos de cada recusa.
- CA3: com uma versão nova normal publicada, o motor grava o estado em `%LOCALAPPDATA%\Ressoa\atualizacao.json` em até 2 min do início e mostra uma notificação do Windows uma vez por versão → teste com manifesto local (variável `RESSOA_MANIFESTO` só em build de debug) e captura da notificação.
- CA4: na interface aparece "Versão X disponível" com Novidades e Atualizar; Atualizar baixa com progresso, confere o SHA-256, roda o instalador em modo silencioso, e o Ressoa volta aberto na versão nova → teste ponta a ponta com duas versões locais.
- CA5: com versão obrigatória (instalada menor que `minima`), a interface só mostra a tela de atualização (sem fechar o aviso nem usar o mixer); se a interface não estiver aberta, o motor a abre na hora e de novo a cada 1 h; o som continua tocando até a instalação → teste com manifesto local.
- CA6: `scripts\publicar-versao.ps1 -Notas "..." [-Obrigatoria]` gera o instalador do main, cria o release `v<versão>` no GitHub, assina o manifesto e faz push no `ressoa-site`; sem `-Obrigatoria`, a `minima` anterior é mantida → rodar com `-Simular` (faz tudo menos release e push) e conferir o JSON e a assinatura.
- CA7: o site mostra no botão Baixar a versão e o tamanho da última, a página `/versoes` lista as versões com data, notas e selo de obrigatória, e um aviso de atualização crítica no topo quando a última é obrigatória; `/atualizacao.json` sai sem cache → build do site e captura das três situações.
- CA8: gates do repositório verdes (`fmt`, `clippy -D warnings`, `test`, ciclomática ≤ 10, `cargo deny`), e lint, `astro check` e build do site sem erro.

## 4. Contexto verificado
- `scripts/gerar-instalador.ps1:41-43`: versão `aaaa.mm.dd.n` (data do último commit + contagem) passada só ao NSIS; os exes usam `CARGO_PKG_VERSION` (0.1.0), ex. `crates/ressoa/src/install.rs:306`.
- `crates/ressoa/src/install.rs:99-113`: `stop_running` fecha a interface e para motor e supervisor antes de copiar, então reinstalar por cima já serve de atualização.
- `installer/ressoa.nsi`: sem administrador, roda `ressoa.exe install` e sobe o motor no fim; aceita `/S` (silencioso) do NSIS.
- `crates/ressoa/src/supervisor.rs:49-106`: processo sem janela que vive o tempo todo (com thread de mensagens); lugar da checagem periódica.
- `crates/ressoa/src/install.rs:246-280`: atalhos via `IShellLinkW`; falta o AppUserModelID que a notificação do Windows exige.
- `crates/ressoa-ui/src/app.rs:432-442`: barra de status embaixo e `status::toast`; `crates/ressoa-ui/src/cli.rs`: argumentos `--gaveta` e `--sem-foco`.
- O app não usa rede hoje; o crate `windows` 0.62 já é dependência (WinHTTP, CNG e WinRT de notificação são features dele).
- `site/.gitea/workflows/deploy.yml`: push na main do `ressoa-site` publica em produção.

## 5. Desenho
- **Versão:** `build.rs` no `ressoa-config` calcula `aaaa.mm.dd.n` pelo git (mesma fórmula do script) e expõe `ressoa_config::VERSAO`; sem git vira `0.0.0` e a atualização fica desligada (build de desenvolvimento nunca se sobrescreve).
- **Manifesto** `https://ressoa.evandro.dev.br/atualizacao.json`: `{"dados":"<texto JSON>","assinatura":"<base64>"}`; `dados` = `{"versao","publicada","minima","obrigatoria","url","tamanho","sha256","notas":[...]}`. Assinatura ECDSA P-256 com SHA-256, formato r||s (64 bytes), sobre os bytes exatos de `dados`. Chave pública embutida no app.
- **Obrigatória** = versão instalada < `minima`. `-Obrigatoria` põe `minima` = versão publicada; sem ele, a `minima` do manifesto anterior continua. Quem pulou várias versões também é pego.
- **Rede e cripto sem crate novo:** WinHTTP (HTTPS, segue o redirect do GitHub) e CNG (`BCryptVerifySignature`, SHA-256 incremental) pelo crate `windows`, num módulo `ressoa-win::atualizacao_net`. A chave privada fica no repositório de chaves do Windows deste PC (CNG, `Ressoa-Atualizacao`), criada pelo script na primeira publicação; o PowerShell 5.1 assina com `ECDsaCng`.
- **Lógica pura** (versões, validação do manifesto, decisão) em `ressoa-config::atualizacao`, testável sem rede.
- **Motor:** thread no supervisor: 60 s depois de ligar e a cada 6 h (1 h com obrigatória pendente) baixa o manifesto, valida, grava `atualizacao.json` e decide: nova normal, notificação (uma vez por versão); obrigatória, abre `ressoa-ui --atualizacao`.
- **Interface:** lê `atualizacao.json` ao abrir e a cada minuto. Normal: faixa no topo "Versão X disponível" com Novidades, Atualizar e Agora não (esconde até a próxima versão). Obrigatória: tela inteira com notas e Atualizar agora. Atualizar baixa para `%LOCALAPPDATA%\Ressoa\atualizacao\`, confere tamanho e SHA-256, roda `instalador /S /abrir` destacado e fecha.
- **Instalador:** com `/abrir`, abre `ressoa-ui.exe` no fim também no modo silencioso. `install.rs` grava o AppUserModelID `Evandro.Ressoa` no atalho e usa `VERSAO` em `DisplayVersion`.
- **Publicação** (`scripts/publicar-versao.ps1`): roda `gerar-instalador.ps1`; calcula SHA-256 e tamanho; `gh release create v<versão>` no `edevbr/ressoa` com as notas; lê a `minima` atual de `site/public/atualizacao.json`; assina; grava `site/public/atualizacao.json` e acrescenta a versão em `site/src/data/versoes.json`; commit e push no `ressoa-site` (dispara o deploy). Ordem: release antes do manifesto, para a URL já existir.
- **Site:** `versoes.json` alimenta o botão Baixar (link direto do instalador da última versão, com versão e tamanho), a página `/versoes` e a faixa crítica; `vercel.json` com `Cache-Control: no-cache` para `/atualizacao.json`. Sem nenhuma versão publicada, o botão continua levando aos releases.
- Descartado: atualizar pelo próprio Gitea (runners são Linux, o build é Windows); Ed25519 (exigiria crate novo); checar só pela interface (a maioria nunca abre a janela).
- Mapa: criar `crates/ressoa-config/build.rs`, `crates/ressoa-config/src/atualizacao.rs`, `crates/ressoa-win/src/atualizacao_net.rs`, `crates/ressoa/src/atualizacao.rs`, `crates/ressoa-ui/src/screens/atualizacao.rs`, `scripts/publicar-versao.ps1`, `site/src/data/versoes.json`, `site/src/pages/versoes.astro`, `site/vercel.json`; modificar `Cargo.toml` (features do `windows`), `supervisor.rs`, `install.rs`, `cli.rs` (ressoa e ressoa-ui), `app.rs`, `installer/ressoa.nsi`, `site/src/pages/index.astro`.

## 6. Restrições, riscos, suposições
- Riscos: perder a chave privada (formatar o PC) impede publicar atualização que o app aceite. Mitigação: o script exporta uma cópia cifrada com senha (`-ExportarChave`) para o Evandro guardar no backup; o app aceita até 2 chaves públicas para permitir troca.
- Notificação do Windows de app sem pacote: o clique abre o app pelo AppUserModelID do atalho; se não abrir, a faixa na interface cobre (T2 testa isso primeiro).
- O instalador não tem assinatura Authenticode: o SmartScreen não avisa na atualização (o arquivo não ganha a marca de "baixado da internet" pelo WinHTTP), mas avisa no primeiro download pelo site, como hoje.
- Reverter: apagar o release e voltar o `atualizacao.json` anterior no `ressoa-site`.
- Suposições: S1 `gh` autenticado como `edevbr` com escopo `repo` (visto nesta sessão). S2 o NSIS 3 aceita `/S` com as páginas MUI atuais.
- Perguntas abertas: nenhuma.

## 7. Microtasks

### T1 · versão real nos executáveis · N2
- Serve: CA1 · Depende de: nenhuma
- Fazer: `build.rs` no `ressoa-config` com a fórmula de `gerar-instalador.ps1:41-43`; `pub const VERSAO`; `ressoa --version`; `DisplayVersion` em `install.rs:306`; rodapé da interface.
- Verificar: `cargo run -p ressoa -- --version` → mesma string que o script calcula.
- [x] feito

### T2 · spike: notificação do Windows pelo motor · N3
- Serve: CA3 · Depende de: nenhuma
- Fazer: AppUserModelID no atalho (`install.rs:269`) e notificação WinRT com esse ID; confirmar que aparece e que o clique abre o `ressoa-ui`.
- Verificar: captura da notificação e do app aberto pelo clique.
- [x] feito

### T3 · lógica de atualização (pura, com testes primeiro) · N4
- Serve: CA2, CA5 · Depende de: T1
- Fazer: `ressoa-config::atualizacao`: comparar versões, validar `dados` (URL permitida, versão > instalada, campos), decidir nada/normal/obrigatória, estado `atualizacao.json`.
- Verificar: `cargo test -p ressoa-config atualizacao` → casos de recusa e de decisão passam.
- [x] feito

### T4 · rede e assinatura (WinHTTP + CNG) · N4
- Serve: CA2 · Depende de: T3
- Fazer: `ressoa-win::atualizacao_net`: baixar texto e arquivo com SHA-256 incremental; verificar ECDSA P-256; testes com par de chaves de teste gerado no teste.
- Verificar: `cargo test -p ressoa-win atualizacao` → assinatura válida aceita, alterada recusada.
- [x] feito

### CP1 · após T1–T4 · N0
- Verificar: gates do CA8 no workspace + revisão do diff (segurança).

### T5 · checagem no supervisor · N3
- Serve: CA3, CA5 · Depende de: T2, T4
- Fazer: thread com os intervalos do desenho; notificação uma vez por versão; obrigatória abre `ressoa-ui --atualizacao`.
- Verificar: build de debug com `RESSOA_MANIFESTO` local → `atualizacao.json` gravado e notificação vista.
- [x] feito

### T6 · mockups das telas (faixa, obrigatória, site) · N4
- Serve: CA4, CA5, CA7 · Depende de: nenhuma
- Fazer: rodada na folha de revisão: faixa de versão nova, tela obrigatória, botão Baixar com versão, página Versões, faixa crítica do site.
- Verificar: aprovação do Evandro na folha.
- [x] cortada (ver Registro)

### T7 · interface: faixa, tela obrigatória e Atualizar · N3
- Serve: CA4, CA5 · Depende de: T5, T6
- Fazer: `screens/atualizacao.rs` conforme o mockup aprovado; download com progresso; roda `instalador /S /abrir`.
- Verificar: ponta a ponta com duas versões locais (instalada antiga, manifesto local apontando para a nova).
- [x] feito

### T8 · instalador com `/abrir` · N2
- Serve: CA4 · Depende de: nenhuma
- Fazer: `installer/ressoa.nsi`: no fim, com `/abrir` na linha de comando, `Exec "$INSTDIR\ressoa-ui.exe"` também no silencioso.
- Verificar: `Ressoa-Instalador.exe /S /abrir` → instala e abre a interface.
- [x] feito

### CP2 · após T5–T8 · N0
- Verificar: gates + teste ponta a ponta normal e obrigatório.

### T9 · script de publicação · N3
- Serve: CA6 · Depende de: T4, T8
- Fazer: `scripts/publicar-versao.ps1` (com `-Simular`, `-Obrigatoria`, `-ExportarChave`) como no desenho.
- Verificar: `-Simular` → `atualizacao.json` que o app de teste aceita, e `minima` mantida sem `-Obrigatoria`.
- [x] feito

### T10 · site: download, Versões e aviso crítico · N3
- Serve: CA7 · Depende de: T6
- Fazer: `versoes.json`, botão Baixar, `/versoes`, faixa crítica, `vercel.json` sem cache para o manifesto.
- Verificar: lint, `astro check`, build e captura das três situações (sem versão, normal, obrigatória).
- [x] feito

### CP3 · fechamento · N0
- Verificar: todos os CAs; primeira publicação real só com o OK do Evandro.

## 8. Registro
- 2026-12-15: T6 (mockups) cortada por decisão do Evandro (implementar direto, sem rodada de aprovação); as telas seguem o tema da interface e do site.
- 2026-12-15: "Agora não" esconde a faixa até a interface fechar (não grava em disco); a notificação do Windows continua uma por versão.
- 2026-12-15: o instalador só abre a interface com `/abrir` no modo silencioso (no modo com janela a página final já oferece abrir).
- 2026-12-15: comando `ressoa atualizacao` faz uma checagem na hora (diagnóstico e teste de ponta a ponta).
- 2026-12-15: build de depuração aceita `RESSOA_MANIFESTO` e `RESSOA_PREFIXO_TESTE` (servidor local `http://127.0.0.1`) para testar sem publicar; o build de release ignora as duas.
- 2026-12-15: clique na notificação não testado automaticamente; a faixa na interface cobre se o clique não abrir o app.

### Resultado dos critérios (2026-12-15)
- CA1: `ressoa --version` = `Ressoa 2026.12.15.19`, igual ao rodapé da interface e ao DisplayVersion de Aplicativos instalados.
- CA2: testes de recusa em `ressoa-config` (41), `ressoa-win` (assinatura real do PowerShell aceita, dados ou assinatura alterados recusados, URL fora do prefixo, `..`, http) verdes.
- CA3: `ressoa atualizacao` com manifesto local gravou `atualizacao.json` e notificou; o supervisor instalado consultou o site 60 s depois de ligar (log: HTTP 404, sem versão publicada).
- CA4: faixa "Versão 9999.12.15.1 disponível" vista; Atualizar baixou 10.553.506 bytes do servidor local, conferiu o SHA-256, rodou `/S /abrir`, o motor reiniciou e a interface reabriu instalada.
- CA5: tela "Atualização obrigatória" vista (mixer escondido, motor ligado); com a interface aberta o motor não abriu outra.
- CA6: `publicar-versao.ps1 -Simular` gerou manifesto 2026.12.15.20 aceito pelo `ressoa atualizacao`, duas notas, `minima` mantida em 0.0.0.
- CA7: site com botão de versão, `/versoes` e faixa crítica nas três situações (capturas em `omplice-build/shots`), lint, `astro check` e build verdes.
- CA8: fmt, clippy `-D warnings`, `cargo test --workspace`, ciclomática ≤ 10 e `cargo deny` verdes.
