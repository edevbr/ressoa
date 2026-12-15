/*++

Module Name:

    cable.h

Abstract:

    O "cabo": buffer circular que leva o som tocado na saída "Ressoa Microfone
    (entrada do motor)" até a captura "Ressoa Microfone". Um produtor (stream de
    render) e um consumidor (stream de captura), sob um spinlock; sem alocação:
    o buffer é estático e nada é alocado no caminho do áudio.

    Política:
      - os dois pinos do cabo aceitam um formato só (48 kHz, estéreo, PCM 24 bits: endpoints.cpp), então produtor e
        consumidor têm sempre o mesmo formato: o cabo só copia bytes, sem conversão nem checagem de formato;
      - sem consumidor rodando, o som do produtor é descartado;
      - sem som no cabo (produtor parado, vazio ou ainda enchendo), o consumidor
        recebe silêncio. O consumidor só começa a ler depois de um pré-enchimento de um pacote do produtor (o
        intervalo de notificação da saída) mais um do consumidor (o da captura): os dois lados andam em relógios sem
        relação de fase e cada um mexe no cabo um pacote por vez, então menos que isso deixa a leitura achar o cabo
        vazio. Com os dois em 10 ms são 20 ms; com os dois em 128 quadros, 5,3 ms.
--*/

#pragma once

#define RA_CABLE_SIZE           (128 * 1024)    // 455 ms (48 kHz, 2 canais, 24 bits)

// O que o cabo e o stream precisam saber do formato: taxa (relógio do stream) e tamanho do quadro (só quadros inteiros).
typedef struct _CABLE_FORMAT
{
    ULONG   SampleRate;
    USHORT  BlockAlign;
} CABLE_FORMAT;

VOID CableInit();

#if RA_DIAG
// Build de diagnóstico (gerar-driver.ps1 -Diagnostico): contadores do cabo desde o início da captura (é ela quem os
// zera), publicados no registro por stream.cpp. Fora desse build não existem.
typedef struct _CABLE_STATS
{
    ULONG   Primes;         // vezes que a leitura (re)começou depois do pré-enchimento
    ULONG   Underruns;      // leituras que acharam o cabo com menos que o pedido: esvaziou e reprepara
    ULONG   Drops;          // escritas em que parte do som foi descartada por falta de espaço
    ULONG   MinFill;        // menor ocupação (bytes) depois de uma leitura completa; MAXULONG se nenhuma
} CABLE_STATS;

VOID CableGetStats(_Out_ CABLE_STATS * Stats);
#define CABLE_DIAG(statement)   statement
#else
#define CABLE_DIAG(statement)
#endif

//
// Chamadas de SetState: Start no RUN, Stop ao sair dele. Produtor = render. PacketFrames é o pacote do stream (quadros
// por intervalo de notificação); só a captura o usa, para o pré-enchimento.
//
VOID CableStart(_In_ BOOLEAN Producer, _In_ const CABLE_FORMAT * Format, _In_ ULONG PacketFrames);
VOID CableStop(_In_ BOOLEAN Producer);

//
// Produtor: entrega bytes (múltiplo de BlockAlign) ao cabo. Descarta o que não couber.
//
VOID CableWrite(_In_reads_bytes_(Bytes) const UCHAR * Source, _In_ ULONG Bytes);

//
// Consumidor: copia até Bytes do cabo; devolve quantos copiou (o resto o chamador
// preenche com silêncio).
//
ULONG CableRead(_Out_writes_bytes_to_(Bytes, return) UCHAR * Dest, _In_ ULONG Bytes);
