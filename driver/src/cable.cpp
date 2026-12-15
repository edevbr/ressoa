/*++

Module Name:

    cable.cpp

Abstract:

    Buffer circular do cabo (ver cable.h). Tudo aqui roda em até DISPATCH_LEVEL.
--*/

#include "ressoa.h"
#include "cable.h"

#pragma code_seg()

typedef struct _CABLE
{
    KSPIN_LOCK      Lock;
    ULONG           ReadPos;
    ULONG           WritePos;
    ULONG           Fill;
    ULONG           Prefill;
    BOOLEAN         ProducerRunning;
    BOOLEAN         ConsumerRunning;
    BOOLEAN         Primed;
    CABLE_FORMAT    Format;                 // formato do produtor
    UCHAR           Ring[RA_CABLE_SIZE];
} CABLE;

static CABLE g_Cable;

static VOID CableReset()
{
    g_Cable.ReadPos = 0;
    g_Cable.WritePos = 0;
    g_Cable.Fill = 0;
    g_Cable.Primed = FALSE;
}

static BOOLEAN CableSameFormat(_In_ const CABLE_FORMAT * A, _In_ const CABLE_FORMAT * B)
{
    return A->SampleRate == B->SampleRate &&
           A->Channels == B->Channels &&
           A->BitsPerSample == B->BitsPerSample &&
           A->IsFloat == B->IsFloat &&
           A->BlockAlign == B->BlockAlign;
}

VOID CableInit()
{
    RtlZeroMemory(&g_Cable, sizeof(g_Cable));
    KeInitializeSpinLock(&g_Cable.Lock);
}

VOID CableStart(_In_ BOOLEAN Producer, _In_ const CABLE_FORMAT * Format)
{
    KIRQL irql;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    CableReset();
    if (Producer)
    {
        g_Cable.Format = *Format;
        g_Cable.Prefill = (ULONG)(((ULONGLONG)Format->SampleRate * RA_CABLE_PREFILL_MS / 1000) * Format->BlockAlign);
        g_Cable.ProducerRunning = TRUE;
    }
    else
    {
        g_Cable.ConsumerRunning = TRUE;
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);
}

VOID CableStop(_In_ BOOLEAN Producer)
{
    KIRQL irql;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    if (Producer)
    {
        g_Cable.ProducerRunning = FALSE;
    }
    else
    {
        g_Cable.ConsumerRunning = FALSE;
        CableReset();
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);
}

VOID CableWrite(_In_reads_bytes_(Bytes) const UCHAR * Source, _In_ ULONG Bytes)
{
    KIRQL irql;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    // BlockAlign zero (formato inválido) dividiria por zero abaixo: em kernel isso é tela azul.
    if (g_Cable.ProducerRunning && g_Cable.ConsumerRunning && g_Cable.Format.BlockAlign != 0)
    {
        ULONG count = min(Bytes, RA_CABLE_SIZE - g_Cable.Fill);   // o excesso é descartado
        count -= count % g_Cable.Format.BlockAlign;               // sempre quadros inteiros

        ULONG first = min(count, RA_CABLE_SIZE - g_Cable.WritePos);
        RtlCopyMemory(g_Cable.Ring + g_Cable.WritePos, Source, first);
        RtlCopyMemory(g_Cable.Ring, Source + first, count - first);

        g_Cable.WritePos = (g_Cable.WritePos + count) % RA_CABLE_SIZE;
        g_Cable.Fill += count;
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);
}

ULONG CableRead(_In_ const CABLE_FORMAT * Format, _Out_writes_bytes_to_(Bytes, return) UCHAR * Dest, _In_ ULONG Bytes)
{
    KIRQL irql;
    ULONG count = 0;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    if (CableSameFormat(Format, &g_Cable.Format) && (g_Cable.Primed || g_Cable.Fill >= g_Cable.Prefill))
    {
        g_Cable.Primed = TRUE;

        count = min(Bytes, g_Cable.Fill);

        ULONG first = min(count, RA_CABLE_SIZE - g_Cable.ReadPos);
        RtlCopyMemory(Dest, g_Cable.Ring + g_Cable.ReadPos, first);
        RtlCopyMemory(Dest + first, g_Cable.Ring, count - first);

        g_Cable.ReadPos = (g_Cable.ReadPos + count) % RA_CABLE_SIZE;
        g_Cable.Fill -= count;

        if (count < Bytes)
        {
            g_Cable.Primed = FALSE;     // esvaziou: volta a encher antes de ler de novo
        }
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);

    return count;
}
