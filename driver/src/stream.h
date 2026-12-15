/*++

Module Name:

    stream.h

Abstract:

    Stream WaveRT. Não há hardware: o "DMA" é simulado pelo relógio (QPC). A
    cada tick do timer (ou a cada GetPosition) a posição avança o equivalente
    ao tempo decorrido e os bytes que "passaram" são tratados conforme o tipo
    do endpoint: descartados, entregues ao cabo ou preenchidos a partir do cabo.
--*/

#pragma once

#include "cable.h"

#define RA_MAX_EVENTS       8       // eventos de notificação registrados ao mesmo tempo
#define RA_POLL_MS          10      // período do timer quando o cliente não usa notificação
#define RA_MIN_PERIOD_HNS   10000   // piso do período do timer, 1 ms (timer de alta resolução abaixo disso gasta energia)

class CMiniportWaveRT;

class CMiniportWaveRTStream :
    public IMiniportWaveRTStreamNotification,
    public CUnknown
{
public:
    DECLARE_STD_UNKNOWN();
    DEFINE_STD_CONSTRUCTOR(CMiniportWaveRTStream);
    ~CMiniportWaveRTStream();

    IMP_IMiniportWaveRTStream;
    IMP_IMiniportWaveRTStreamNotification;

    NTSTATUS Init(
        _In_ CMiniportWaveRT *  Miniport,
        _In_ PPORTWAVERTSTREAM  PortStream,
        _In_ BOOLEAN            Capture,
        _In_ ENDPOINT_KIND      Kind,
        _In_ PKSDATAFORMAT      DataFormat);

    VOID OnTimer();

private:
    VOID Advance(_In_ ULONGLONG NowHns);
    VOID MoveBytes(_In_ ULONG Offset, _In_ ULONG Bytes);
    ULONGLONG NowHns();
    ULONGLONG PeriodHns() const { return m_Notify ? m_PeriodHns : (ULONGLONG)RA_POLL_MS * 10000; }
    ULONG PacketFrames() const { return (ULONG)(PeriodHns() * m_Format.SampleRate / 10000000); }
    NTSTATUS MapBuffer(_In_ ULONG RequestedSize, _Out_ PMDL * Mdl, _Out_ ULONG * ActualSize);
    VOID UnmapBuffer(_In_opt_ PMDL Mdl);

    CMiniportWaveRT *       m_pMiniport = nullptr;
    PPORTWAVERTSTREAM       m_pPortStream = nullptr;
    BOOLEAN                 m_Capture = FALSE;
    ENDPOINT_KIND           m_Kind = EndpointDiscard;

    // Formato negociado (fixo durante a vida do stream).
    CABLE_FORMAT            m_Format = {};
    ULONG                   m_BytesPerSec = 0;

    // Buffer do cliente.
    PUCHAR                  m_pDma = nullptr;
    ULONG                   m_DmaSize = 0;
    ULONGLONG               m_PeriodHns = 0;        // intervalo de notificação do cliente, em 100 ns
    BOOLEAN                 m_Notify = FALSE;       // cliente usa eventos de notificação

    // Relógio simulado; tudo abaixo é protegido por m_Lock.
    KSPIN_LOCK              m_Lock = 0;
    KSSTATE                 m_State = KSSTATE_STOP;
    PEX_TIMER               m_pTimer = nullptr;
    LARGE_INTEGER           m_QpcFrequency = {};
    ULONGLONG               m_LastHns = 0;
    ULONGLONG               m_NextTick = 0;         // instante (100 ns, QPC) do próximo disparo do timer
    ULONGLONG               m_FrameRemainder = 0;   // resto de (hns * taxa) entre dois avanços
    ULONGLONG               m_LinearPosition = 0;   // bytes desde o último STOP
    PKEVENT                 m_Events[RA_MAX_EVENTS] = {};

#if RA_DIAG
    // Estatísticas do build de diagnóstico (gerar-driver.ps1 -Diagnostico); publicadas no registro ao fechar o stream.
    VOID PublishDiag();
    ULONG                   m_DiagTicks = 0;        // disparos do timer em RUN
    ULONG                   m_DiagLostTicks = 0;    // períodos inteiros perdidos (disparo atrasado mais que um período)
    ULONGLONG               m_DiagMaxLateHns = 0;   // maior atraso de um disparo sobre o horário previsto
    ULONG                   m_DiagLate[3] = {};     // disparos atrasados mais que 0,5 ms, 1 ms e 2 ms
    ULONG                   m_DiagEarly = 0;        // disparos antes do horário previsto (relógio do timer contra o QPC)
    ULONG                   m_DiagStaleReads = 0;   // leituras do buffer de render que ainda tinham a marca: o motor de áudio não escreveu a tempo
#endif
};
