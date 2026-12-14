# Roteiro: compartilhamento de tela sem eco (CA15)

Objetivo: com o Ressoa rodando, quem assiste ao seu compartilhamento da tela inteira no Discord ouve o jogo, mas não ouve a própria voz nem a sua voz duas vezes.

## Teste automático (sem chamada)
1. Com o Ressoa rodando, abra um terminal e rode `ressoa-bench share-test`.
2. Ele toca um tom de 1 kHz no "Sonar - Chat" a partir de um processo (as "vozes da chamada") e um tom de 700 Hz no "Sonar - Gaming" a partir de outro (o "jogo"), liga o mic de passagem gravando do "Sonar - Microphone" e captura o áudio como o Discord faz na tela inteira (captura por processo que exclui o processo das vozes).
3. Passa quando as três linhas mostram `[ok]`: vozes abaixo de -90 dBFS, jogo acima de -30 dBFS e tudo que o Ressoa toca em silêncio. Sai com código 0.

Resultado em 2026-12-14 com a saída exclusiva no PRO X 2: vozes -124,1 dBFS, jogo -12,0 dBFS, Ressoa -240 dBFS (silêncio digital), com o mic de passagem ativo e exclusivo.
Controle: com `output.exclusive = false` o mesmo teste falha (vozes -12,0 dBFS), que é o defeito do Sonar reproduzido.

## Teste ao vivo (com uma pessoa na chamada)
1. Confirme no Ressoa, aba Dispositivos, que "Proteção para compartilhamento de tela" está ativa (ou `ressoa status` mostra "Saída exclusiva: sim").
2. Entre numa chamada com outra pessoa e compartilhe a tela inteira com som.
3. Peça à pessoa para falar. Ela não deve ouvir a própria voz voltando pelo seu compartilhamento.
4. Abra um jogo ou um vídeo no navegador. A pessoa deve ouvir esse som uma vez só, sem eco.
5. Fale você. A pessoa deve ouvir sua voz uma vez só (pelo microfone da chamada).
