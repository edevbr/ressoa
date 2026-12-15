/*++

Module Name:

    wave.h

Abstract:

    Miniport WaveRT: um por endpoint. Descreve os formatos e cria o stream.
--*/

#pragma once

class CMiniportWaveRT :
    public IMiniportWaveRT,
    public IMiniportAudioSignalProcessing,
    public CUnknown
{
public:
    DECLARE_STD_UNKNOWN();

    CMiniportWaveRT(_In_opt_ PUNKNOWN UnknownOuter, _In_ const ENDPOINT * Endpoint)
        : CUnknown(UnknownOuter), m_pEndpoint(Endpoint), m_Streams(0)
    {
    }

    ~CMiniportWaveRT() {}

    IMP_IMiniportWaveRT;
    IMP_IMiniportAudioSignalProcessing;

    // O stream chama ao ser destruído (devolve a vaga criada em NewStream).
    VOID StreamClosed();

    NTSTATUS PropertyHandlerProposedFormat(_In_ PPCPROPERTY_REQUEST PropertyRequest);
    NTSTATUS PropertyHandlerProposedFormat2(_In_ PPCPROPERTY_REQUEST PropertyRequest);

private:
    ULONG HostPin() const { return m_pEndpoint->Capture ? RA_WAVE_CAPTURE_HOST : RA_WAVE_RENDER_HOST; }
    NTSTATUS IsFormatSupported(_In_ PKSDATAFORMAT DataFormat);

    const ENDPOINT *    m_pEndpoint;
    LONG                m_Streams;      // streams abertos (o pino de host aceita 1)
};
