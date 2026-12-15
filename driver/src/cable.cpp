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
    ULONG           ProducerFrames;         // pacote (quadros por notificação) de cada lado, em RUN
    ULONG           ConsumerFrames;
    BOOLEAN         ProducerRunning;
    BOOLEAN         ConsumerRunning;
    BOOLEAN         Primed;
#if RA_DIAG
    CABLE_STATS     Stats;
#endif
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

#if RA_DIAG
VOID CableGetStats(_Out_ CABLE_STATS * Stats)
{
    KIRQL irql;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);
    *Stats = g_Cable.Stats;
    KeReleaseSpinLock(&g_Cable.Lock, irql);
}
#endif

VOID CableInit()
{
    RtlZeroMemory(&g_Cable, sizeof(g_Cable));
    KeInitializeSpinLock(&g_Cable.Lock);
}

VOID CableStart(_In_ BOOLEAN Producer, _In_ const CABLE_FORMAT * Format, _In_ ULONG PacketFrames)
{
    KIRQL irql;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    CableReset();
    if (Producer)
    {
        g_Cable.Format = *Format;
        g_Cable.ProducerFrames = PacketFrames;
        g_Cable.ProducerRunning = TRUE;
    }
    else
    {
        g_Cable.ConsumerFrames = PacketFrames;
        g_Cable.ConsumerRunning = TRUE;
        CABLE_DIAG(RtlZeroMemory(&g_Cable.Stats, sizeof(g_Cable.Stats)));       // as estatísticas são de uma captura
        CABLE_DIAG(g_Cable.Stats.MinFill = MAXULONG);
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
        CABLE_DIAG(g_Cable.Stats.Drops += (count < Bytes));

        ULONG first = min(count, RA_CABLE_SIZE - g_Cable.WritePos);
        RtlCopyMemory(g_Cable.Ring + g_Cable.WritePos, Source, first);
        RtlCopyMemory(g_Cable.Ring, Source + first, count - first);

        g_Cable.WritePos = (g_Cable.WritePos + count) % RA_CABLE_SIZE;
        g_Cable.Fill += count;
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);
}

ULONG CableRead(_Out_writes_bytes_to_(Bytes, return) UCHAR * Dest, _In_ ULONG Bytes)
{
    KIRQL irql;
    ULONG count = 0;

    KeAcquireSpinLock(&g_Cable.Lock, &irql);

    // Pré-enchimento: o produtor entrega um pacote por vez e o consumidor leva um pacote por vez, em relógios sem
    // relação de fase; com um pacote do produtor mais um do consumidor guardados, nenhuma leitura chega a achar o
    // cabo vazio. O Fill sobe em degraus do pacote do produtor, então o que se espera na prática é o degrau acima.
    // Nunca mais que metade do buffer, para o cabo sempre poder encher.
    ULONG prefill = min((g_Cable.ProducerFrames + g_Cable.ConsumerFrames) * (ULONG)g_Cable.Format.BlockAlign,
                        (ULONG)RA_CABLE_SIZE / 2);

    if (g_Cable.Primed || g_Cable.Fill >= prefill)
    {
        CABLE_DIAG(g_Cable.Stats.Primes += !g_Cable.Primed);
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
            CABLE_DIAG(g_Cable.Stats.Underruns++);
        }
        CABLE_DIAG(else { g_Cable.Stats.MinFill = min(g_Cable.Stats.MinFill, g_Cable.Fill); });
    }

    KeReleaseSpinLock(&g_Cable.Lock, irql);

    return count;
}
