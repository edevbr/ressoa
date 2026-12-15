/*++

Module Name:

    cable.h

Abstract:

    O "cabo": buffer circular que leva o som tocado na saída "Ressoa Microfone
    (entrada do motor)" até a captura "Ressoa Microfone". Um produtor (stream de
    render) e um consumidor (stream de captura), sob um spinlock; sem alocação:
    o buffer é estático e nada é alocado no caminho do áudio.

    Política:
      - o cabo carrega o formato do produtor; o consumidor só recebe som se o
        formato dele for idêntico (sem conversão no kernel); senão, silêncio;
      - sem consumidor rodando, o som do produtor é descartado;
      - sem som no cabo (produtor parado, vazio ou ainda enchendo), o consumidor
        recebe silêncio. O consumidor só começa a ler depois de um pré-enchimento
        (RA_CABLE_PREFILL_MS), para absorver a diferença de fase entre os dois relógios.
--*/

#pragma once

#define RA_CABLE_SIZE           (128 * 1024)    // 341 ms no pior caso (48 kHz, 2 canais, float)
#define RA_CABLE_PREFILL_MS     20

typedef struct _CABLE_FORMAT
{
    ULONG   SampleRate;
    USHORT  Channels;
    USHORT  BitsPerSample;
    BOOLEAN IsFloat;
    USHORT  BlockAlign;
} CABLE_FORMAT;

VOID CableInit();

//
// Chamadas de SetState: Start no RUN, Stop ao sair dele. Produtor = render.
//
VOID CableStart(_In_ BOOLEAN Producer, _In_ const CABLE_FORMAT * Format);
VOID CableStop(_In_ BOOLEAN Producer);

//
// Produtor: entrega bytes (múltiplo de BlockAlign) ao cabo. Descarta o que não couber.
//
VOID CableWrite(_In_reads_bytes_(Bytes) const UCHAR * Source, _In_ ULONG Bytes);

//
// Consumidor: copia até Bytes do cabo; devolve quantos copiou (o resto o chamador
// preenche com silêncio).
//
ULONG CableRead(_In_ const CABLE_FORMAT * Format, _Out_writes_bytes_to_(Bytes, return) UCHAR * Dest, _In_ ULONG Bytes);
