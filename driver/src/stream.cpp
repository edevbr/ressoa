/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    stream.cpp

Abstract:

    Stream WaveRT sem hardware (ver stream.h). Base: minwavertstream.cpp do
    SimpleAudioSample, sem salvar em arquivo, gerador de tom, DRM nem modo de pacote.
--*/

#include "ressoa.h"
#include "wave.h"
#include "stream.h"

#define RA_MAX_BUFFER       (4 * 1024 * 1024)       // teto do buffer pedido pelo cliente

EXT_CALLBACK TimerNotifyRT;

//=============================================================================
#pragma code_seg("PAGE")

CMiniportWaveRTStream::~CMiniportWaveRTStream()
{
    PAGED_CODE();

    if (m_pTimer)
    {
        // Cancela e espera qualquer callback em andamento terminar.
        ExDeleteTimer(m_pTimer, TRUE, TRUE, NULL);
        m_pTimer = NULL;
    }

#if RA_DIAG
    PublishDiag();
#endif

    if (m_pMiniport)
    {
        m_pMiniport->StreamClosed();
        m_pMiniport->Release();
        m_pMiniport = NULL;
    }
}

NTSTATUS CMiniportWaveRTStream::Init(
    _In_ CMiniportWaveRT *  Miniport,
    _In_ PPORTWAVERTSTREAM  PortStream,
    _In_ BOOLEAN            Capture,
    _In_ ENDPOINT_KIND      Kind,
    _In_ PKSDATAFORMAT      DataFormat)
{
    PAGED_CODE();

    // O stream passa a ser dono da contagem de instâncias do miniport (devolvida no destrutor).
    m_pMiniport = Miniport;
    m_pMiniport->AddRef();

    m_pPortStream = PortStream;
    m_Capture = Capture;
    m_Kind = Kind;
    m_State = KSSTATE_STOP;
    KeInitializeSpinLock(&m_Lock);

    // IsFormatSupported já validou o formato contra a tabela do endpoint.
    PWAVEFORMATEX wfx = reinterpret_cast<PWAVEFORMATEX>(DataFormat + 1);

    m_Format.SampleRate = wfx->nSamplesPerSec;
    m_Format.BlockAlign = wfx->nBlockAlign;
    m_BytesPerSec = wfx->nAvgBytesPerSec;

    if (m_Format.SampleRate == 0 || m_Format.BlockAlign == 0 || m_BytesPerSec == 0)
    {
        return STATUS_INVALID_PARAMETER;
    }

    KeQueryPerformanceCounter(&m_QpcFrequency);

    m_pTimer = ExAllocateTimer(TimerNotifyRT, this, EX_TIMER_HIGH_RESOLUTION);
    if (m_pTimer == NULL)
    {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    return STATUS_SUCCESS;
}

#if RA_DIAG
//
// Build de diagnóstico: grava as estatísticas do stream em
// HKLM\SYSTEM\CurrentControlSet\Services\RessoaAudio\Diag, um valor de texto por tipo de endpoint (Discard, CableIn,
// CableOut) com os números do último stream desse tipo. Em CableOut entram também os contadores do cabo. Só com PASSIVE_LEVEL
// (o destrutor), nada no caminho do áudio.
//
VOID CMiniportWaveRTStream::PublishDiag()
{
    PAGED_CODE();

    static const WCHAR * const names[] = { L"Discard", L"CableIn", L"CableOut" };
    WCHAR text[320];
    CABLE_STATS cable = {};

    if (m_Kind == EndpointCableOut)
    {
        CableGetStats(&cable);
    }

    if (!NT_SUCCESS(RtlStringCbPrintfW(
            text, sizeof(text),
            L"%s periodHns=%I64u ticks=%lu lostTicks=%lu maxLateHns=%I64u late>0.5/1/2ms=%lu/%lu/%lu early=%lu staleReads=%lu | cable primes=%lu underruns=%lu drops=%lu minFillFrames=%lu",
            m_Capture ? L"capture" : L"render", m_PeriodHns, m_DiagTicks, m_DiagLostTicks, m_DiagMaxLateHns,
            m_DiagLate[0], m_DiagLate[1], m_DiagLate[2], m_DiagEarly, m_DiagStaleReads,
            cable.Primes, cable.Underruns, cable.Drops,
            (cable.MinFill == MAXULONG || m_Format.BlockAlign == 0) ? 0UL : cable.MinFill / m_Format.BlockAlign)))
    {
        return;
    }

    UNICODE_STRING keyName = RTL_CONSTANT_STRING(
        L"\\Registry\\Machine\\SYSTEM\\CurrentControlSet\\Services\\RessoaAudio\\Diag");
    OBJECT_ATTRIBUTES attributes;
    InitializeObjectAttributes(&attributes, &keyName, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);

    HANDLE key;
    if (!NT_SUCCESS(ZwCreateKey(&key, KEY_SET_VALUE, &attributes, 0, NULL, REG_OPTION_VOLATILE, NULL)))
    {
        return;
    }

    UNICODE_STRING valueName;
    size_t bytes = 0;

    RtlInitUnicodeString(&valueName, names[m_Kind]);
    if (NT_SUCCESS(RtlStringCbLengthW(text, sizeof(text), &bytes)))
    {
        ZwSetValueKey(key, &valueName, 0, REG_SZ, text, (ULONG)bytes + sizeof(WCHAR));
    }

    ZwClose(key);
}
#endif

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::NonDelegatingQueryInterface(
    _In_ REFIID             Interface,
    _COM_Outptr_ PVOID *    Object)
{
    PAGED_CODE();

    if (IsEqualGUIDAligned(Interface, IID_IUnknown))
    {
        *Object = PVOID(PUNKNOWN(PMINIPORTWAVERTSTREAMNOTIFICATION(this)));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniportWaveRTStream))
    {
        *Object = PVOID(PMINIPORTWAVERTSTREAM(this));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniportWaveRTStreamNotification))
    {
        *Object = PVOID(PMINIPORTWAVERTSTREAMNOTIFICATION(this));
    }
    else
    {
        *Object = NULL;
        return STATUS_INVALID_PARAMETER;
    }

    PUNKNOWN(*Object)->AddRef();
    return STATUS_SUCCESS;
}

// MapBuffer, UnmapBuffer e o registro de eventos tomam o spinlock do stream: ficam em código não paginável.
#pragma code_seg()

//
// Aloca e mapeia o buffer do cliente (comum às duas formas de alocação).
//
NTSTATUS CMiniportWaveRTStream::MapBuffer(_In_ ULONG RequestedSize, _Out_ PMDL * Mdl, _Out_ ULONG * ActualSize)
{
    *Mdl = NULL;
    *ActualSize = 0;

    if (m_pDma != NULL)
    {
        return STATUS_INVALID_DEVICE_STATE;
    }

    if (RequestedSize < m_Format.BlockAlign)
    {
        return STATUS_INVALID_PARAMETER;
    }

    RequestedSize = min(RequestedSize, (ULONG)RA_MAX_BUFFER);

    PHYSICAL_ADDRESS highAddress;
    highAddress.QuadPart = MAXULONG;

    PMDL mdl = m_pPortStream->AllocatePagesForMdl(highAddress, RequestedSize);
    if (mdl == NULL)
    {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    // O MDL pode vir menor que o pedido; o tamanho útil é sempre de quadros inteiros.
    ULONG actual = min(RequestedSize, MmGetMdlByteCount(mdl));
    actual -= actual % m_Format.BlockAlign;
    if (actual == 0)
    {
        m_pPortStream->FreePagesFromMdl(mdl);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    // O acesso do driver ao buffer é por software; o tipo de cache não pode exigir alinhamento especial.
    PUCHAR va = static_cast<PUCHAR>(m_pPortStream->MapAllocatedPages(mdl, MmCached));
    if (va == NULL)
    {
        m_pPortStream->FreePagesFromMdl(mdl);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    KIRQL irql;
    KeAcquireSpinLock(&m_Lock, &irql);
    m_pDma = va;
    m_DmaSize = actual;
    KeReleaseSpinLock(&m_Lock, irql);

    *Mdl = mdl;
    *ActualSize = actual;
    return STATUS_SUCCESS;
}

VOID CMiniportWaveRTStream::UnmapBuffer(_In_opt_ PMDL Mdl)
{
    KIRQL irql;
    KeAcquireSpinLock(&m_Lock, &irql);
    PUCHAR va = m_pDma;
    m_pDma = NULL;
    m_DmaSize = 0;
    m_Notify = FALSE;
    KeReleaseSpinLock(&m_Lock, irql);

    if (Mdl != NULL)
    {
        if (va != NULL)
        {
            m_pPortStream->UnmapAllocatedPages(va, Mdl);
        }
        m_pPortStream->FreePagesFromMdl(Mdl);
    }
}

#pragma code_seg("PAGE")

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::AllocateAudioBuffer(
    _In_  ULONG                 RequestedSize,
    _Out_ PMDL *                AudioBufferMdl,
    _Out_ ULONG *               ActualSize,
    _Out_ ULONG *               OffsetFromFirstPage,
    _Out_ MEMORY_CACHING_TYPE * CacheType)
{
    PAGED_CODE();

    NTSTATUS status = MapBuffer(RequestedSize, AudioBufferMdl, ActualSize);
    if (NT_SUCCESS(status))
    {
        m_Notify = FALSE;
        *OffsetFromFirstPage = 0;
        *CacheType = MmCached;
    }
    return status;
}

STDMETHODIMP_(VOID) CMiniportWaveRTStream::FreeAudioBuffer(_In_opt_ PMDL AudioBufferMdl, _In_ ULONG BufferSize)
{
    UNREFERENCED_PARAMETER(BufferSize);
    PAGED_CODE();

    UnmapBuffer(AudioBufferMdl);
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::AllocateBufferWithNotification(
    _In_  ULONG                 NotificationCount,
    _In_  ULONG                 RequestedSize,
    _Out_ PMDL *                AudioBufferMdl,
    _Out_ ULONG *               ActualSize,
    _Out_ ULONG *               OffsetFromFirstPage,
    _Out_ MEMORY_CACHING_TYPE * CacheType)
{
    PAGED_CODE();

    if (NotificationCount == 0 || RequestedSize % NotificationCount != 0)
    {
        return STATUS_INVALID_PARAMETER;
    }

    NTSTATUS status = MapBuffer(RequestedSize, AudioBufferMdl, ActualSize);
    if (NT_SUCCESS(status))
    {
        // Um evento por intervalo de notificação; o timer bate nesse ritmo, em 100 ns: com o pacote mínimo de 128
        // quadros (2,667 ms a 48 kHz) o milissegundo inteiro faria o relógio correr 33 % rápido.
        ULONGLONG bufferHns = (ULONGLONG)*ActualSize * 10000000 / m_BytesPerSec;

        m_Notify = TRUE;
        m_PeriodHns = max(bufferHns / NotificationCount, (ULONGLONG)RA_MIN_PERIOD_HNS);
        *OffsetFromFirstPage = 0;
        *CacheType = MmCached;
    }
    return status;
}

STDMETHODIMP_(VOID) CMiniportWaveRTStream::FreeBufferWithNotification(_In_ PMDL AudioBufferMdl, _In_ ULONG BufferSize)
{
    UNREFERENCED_PARAMETER(BufferSize);
    PAGED_CODE();

    UnmapBuffer(AudioBufferMdl);
}

#pragma code_seg()

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::RegisterNotificationEvent(_In_ PKEVENT NotificationEvent)
{
    NTSTATUS status = STATUS_INSUFFICIENT_RESOURCES;
    KIRQL irql;

    KeAcquireSpinLock(&m_Lock, &irql);

    for (ULONG i = 0; i < RA_MAX_EVENTS; i++)
    {
        if (m_Events[i] == NotificationEvent)
        {
            status = STATUS_UNSUCCESSFUL;           // já registrado
            break;
        }
    }

    if (status == STATUS_INSUFFICIENT_RESOURCES)
    {
        for (ULONG i = 0; i < RA_MAX_EVENTS; i++)
        {
            if (m_Events[i] == NULL)
            {
                m_Events[i] = NotificationEvent;
                status = STATUS_SUCCESS;
                break;
            }
        }
    }

    KeReleaseSpinLock(&m_Lock, irql);
    return status;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::UnregisterNotificationEvent(_In_ PKEVENT NotificationEvent)
{
    NTSTATUS status = STATUS_NOT_FOUND;
    KIRQL irql;

    KeAcquireSpinLock(&m_Lock, &irql);

    for (ULONG i = 0; i < RA_MAX_EVENTS; i++)
    {
        if (m_Events[i] == NotificationEvent)
        {
            m_Events[i] = NULL;
            status = STATUS_SUCCESS;
            break;
        }
    }

    KeReleaseSpinLock(&m_Lock, irql);
    return status;
}

#pragma code_seg("PAGE")

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::SetFormat(_In_ PKSDATAFORMAT DataFormat)
{
    UNREFERENCED_PARAMETER(DataFormat);
    PAGED_CODE();

    return STATUS_NOT_SUPPORTED;                    // o formato é fixo desde NewStream
}

STDMETHODIMP_(VOID) CMiniportWaveRTStream::GetHWLatency(_Out_ KSRTAUDIO_HWLATENCY * HwLatency)
{
    PAGED_CODE();

    HwLatency->FifoSize = 0;
    HwLatency->ChipsetDelay = 0;
    HwLatency->CodecDelay = 0;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::GetPositionRegister(_Out_ KSRTAUDIO_HWREGISTER * Register)
{
    UNREFERENCED_PARAMETER(Register);
    PAGED_CODE();

    return STATUS_NOT_IMPLEMENTED;                  // sem registrador de hardware: o PortCls usa GetPosition
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::GetClockRegister(_Out_ KSRTAUDIO_HWREGISTER * Register)
{
    UNREFERENCED_PARAMETER(Register);
    PAGED_CODE();

    return STATUS_NOT_IMPLEMENTED;
}

//=============================================================================
#pragma code_seg()

ULONGLONG CMiniportWaveRTStream::NowHns()
{
    LARGE_INTEGER qpc = KeQueryPerformanceCounter(NULL);
    return KSCONVERT_PERFORMANCE_TIME(m_QpcFrequency.QuadPart, qpc);
}

//
// Trata os bytes do buffer que o "DMA" percorreu. Chamada com m_Lock.
//
VOID CMiniportWaveRTStream::MoveBytes(_In_ ULONG Offset, _In_ ULONG Bytes)
{
    while (Bytes > 0)
    {
        ULONG run = min(Bytes, m_DmaSize - Offset);
        PUCHAR data = m_pDma + Offset;

        if (m_Capture)
        {
            ULONG got = (m_Kind == EndpointCableOut) ? CableRead(data, run) : 0;
            if (got < run)
            {
                RtlZeroMemory(data + got, run - got);       // sem som no cabo: silêncio
            }
        }
        else if (m_Kind == EndpointCableIn)
        {
#if RA_DIAG
            // O que o motor de áudio já escreveu não tem a marca: se o início do trecho ainda a tem, o motor não
            // escreveu esse trecho a tempo e o driver o leria de novo (som repetido no cabo).
            static const UCHAR mark[12] = { 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA };

            m_DiagStaleReads += (run >= sizeof(mark) && RtlCompareMemory(data, mark, sizeof(mark)) == sizeof(mark));
            CableWrite(data, run);
            RtlFillMemory(data, run, 0xAA);
#else
            CableWrite(data, run);
#endif
        }
        // EndpointDiscard: o som que passou simplesmente some.

        Offset = (Offset + run) % m_DmaSize;
        Bytes -= run;
    }
}

//
// Avança a posição pelo tempo decorrido desde a última chamada. Chamada com m_Lock, em RUN.
//
VOID CMiniportWaveRTStream::Advance(_In_ ULONGLONG Now)
{
    ULONGLONG elapsed = (Now > m_LastHns) ? (Now - m_LastHns) : 0;
    m_LastHns = Now;

    if (m_pDma == NULL)
    {
        return;
    }

    // quadros = tempo(100 ns) * taxa / 10^7, carregando o resto para a próxima chamada.
    m_FrameRemainder += elapsed * m_Format.SampleRate;
    ULONGLONG frames = m_FrameRemainder / 10000000ULL;
    m_FrameRemainder %= 10000000ULL;
    if (frames == 0)
    {
        return;
    }

    ULONGLONG bytes = frames * m_Format.BlockAlign;
    ULONGLONG start = m_LinearPosition;
    m_LinearPosition += bytes;

    // Se passou mais que um buffer inteiro, só os últimos m_DmaSize bytes têm dados a tratar.
    ULONG chunk = (ULONG)min(bytes, (ULONGLONG)m_DmaSize);
    ULONGLONG from = start + (bytes - chunk);
    MoveBytes((ULONG)(from % m_DmaSize), chunk);
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::GetPosition(_Out_ PKSAUDIO_POSITION Position)
{
    KIRQL irql;

    KeAcquireSpinLock(&m_Lock, &irql);

    if (m_State == KSSTATE_RUN)
    {
        Advance(NowHns());
    }

    ULONGLONG offset = (m_DmaSize != 0) ? (m_LinearPosition % m_DmaSize) : 0;
    Position->PlayOffset = offset;
    Position->WriteOffset = offset;

    KeReleaseSpinLock(&m_Lock, irql);

    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRTStream::SetState(_In_ KSSTATE State)
{
    KIRQL irql;
    KSSTATE old;

    KeAcquireSpinLock(&m_Lock, &irql);

    old = m_State;

    if (old == KSSTATE_RUN && State != KSSTATE_RUN)
    {
        Advance(NowHns());                          // fecha a posição antes de parar o relógio
    }

    m_State = State;

    if (State == KSSTATE_STOP)
    {
        m_LinearPosition = 0;
        m_FrameRemainder = 0;
    }
    else if (State == KSSTATE_RUN && old != KSSTATE_RUN)
    {
        m_LastHns = NowHns();
        m_NextTick = m_LastHns + PeriodHns();
    }

    KeReleaseSpinLock(&m_Lock, irql);

    if (State == KSSTATE_RUN && old != KSSTATE_RUN)
    {
        if (m_Kind != EndpointDiscard)
        {
            CableStart(!m_Capture, &m_Format, PacketFrames());
        }

        if (m_Notify || m_Kind != EndpointDiscard)
        {
            // Sem notificação e sem cabo, a posição é calculada sob demanda: nem precisa de timer.
            // O ExSetTimer conta em unidades de 100 ns (DueTime relativo é negativo). O timer é de um disparo só e o
            // OnTimer o rearma pelo calendário (m_NextTick): o período do timer do Windows conta a partir do disparo
            // real e acumula o atraso de cada um, o que atrasava o relógio em uns 3 %.
            ExSetTimer(m_pTimer, -(LONGLONG)PeriodHns(), 0, NULL);
        }
    }
    else if (old == KSSTATE_RUN && State != KSSTATE_RUN)
    {
        ExCancelTimer(m_pTimer, NULL);              // um callback em voo vê m_State != RUN e sai

        if (m_Kind != EndpointDiscard)
        {
            CableStop(!m_Capture);
        }
    }

    return STATUS_SUCCESS;
}

VOID CMiniportWaveRTStream::OnTimer()
{
    KIRQL irql;

    KeAcquireSpinLock(&m_Lock, &irql);

    if (m_State == KSSTATE_RUN)
    {
        ULONGLONG now = NowHns();
        ULONGLONG period = PeriodHns();

#if RA_DIAG
        {
            ULONGLONG late = (now > m_NextTick) ? now - m_NextTick : 0;

            m_DiagTicks++;
            m_DiagLostTicks += (ULONG)(late / period);
            m_DiagMaxLateHns = max(m_DiagMaxLateHns, late);
            m_DiagEarly += (now < m_NextTick);
            m_DiagLate[0] += (late > 5000);
            m_DiagLate[1] += (late > 10000);
            m_DiagLate[2] += (late > 20000);
        }
#endif

        Advance(now);

        if (m_Notify)
        {
            for (ULONG i = 0; i < RA_MAX_EVENTS; i++)
            {
                if (m_Events[i] != NULL)
                {
                    KeSetEvent(m_Events[i], IO_NO_INCREMENT, FALSE);
                }
            }
        }

        // Próximo tick: o do calendário que ainda está no futuro (tick perdido por atraso é pulado, a posição não).
        m_NextTick += period;
        if (m_NextTick <= now)
        {
            m_NextTick += ((now - m_NextTick) / period + 1) * period;
        }
        ExSetTimer(m_pTimer, -(LONGLONG)(m_NextTick - now), 0, NULL);
    }

    KeReleaseSpinLock(&m_Lock, irql);
}

VOID TimerNotifyRT(_In_ PEX_TIMER Timer, _In_opt_ PVOID Context)
{
    UNREFERENCED_PARAMETER(Timer);

    if (Context != NULL)
    {
        static_cast<CMiniportWaveRTStream *>(Context)->OnTimer();
    }
}
