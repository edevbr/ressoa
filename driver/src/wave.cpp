/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    wave.cpp

Abstract:

    Miniport WaveRT por endpoint. Base: minwavert.cpp do SimpleAudioSample, sem DRM,
    sem loopback/offload e sem estado de mixer. Os formatos vêm da tabela do endpoint.
--*/

#include "ressoa.h"
#include "wave.h"
#include "stream.h"

#pragma code_seg("PAGE")

NTSTATUS CreateMiniportWaveRT(_Out_ PUNKNOWN * Unknown, _In_ const ENDPOINT * Endpoint)
{
    PAGED_CODE();

    CMiniportWaveRT * obj = new (RESSOA_POOLTAG) CMiniportWaveRT(NULL, Endpoint);
    if (obj == NULL)
    {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    obj->AddRef();
    *Unknown = PUNKNOWN(PMINIPORTWAVERT(obj));
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::NonDelegatingQueryInterface(
    _In_ REFIID             Interface,
    _COM_Outptr_ PVOID *    Object)
{
    PAGED_CODE();

    if (IsEqualGUIDAligned(Interface, IID_IUnknown))
    {
        *Object = PVOID(PUNKNOWN(PMINIPORTWAVERT(this)));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniport))
    {
        *Object = PVOID(PMINIPORT(this));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniportWaveRT))
    {
        *Object = PVOID(PMINIPORTWAVERT(this));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniportAudioSignalProcessing))
    {
        *Object = PVOID(PMINIPORTAudioSignalProcessing(this));
    }
    else
    {
        *Object = NULL;
        return STATUS_INVALID_PARAMETER;
    }

    PUNKNOWN(*Object)->AddRef();
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::GetDescription(_Out_ PPCFILTER_DESCRIPTOR * OutFilterDescriptor)
{
    PAGED_CODE();

    *OutFilterDescriptor = m_pEndpoint->WaveDesc;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::Init(
    _In_ PUNKNOWN       UnknownAdapter,
    _In_ PRESOURCELIST  ResourceList,
    _In_ PPORTWAVERT    Port)
{
    UNREFERENCED_PARAMETER(UnknownAdapter);
    UNREFERENCED_PARAMETER(ResourceList);
    UNREFERENCED_PARAMETER(Port);
    PAGED_CODE();

    return STATUS_SUCCESS;          // sem hardware, sem recursos
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::GetDeviceDescription(_Out_ PDEVICE_DESCRIPTION DmaDeviceDescription)
{
    PAGED_CODE();

    // Dispositivo virtual: o PortCls só precisa de uma descrição plausível para alocar o buffer.
    RtlZeroMemory(DmaDeviceDescription, sizeof(DEVICE_DESCRIPTION));
    DmaDeviceDescription->Master = TRUE;
    DmaDeviceDescription->ScatterGather = TRUE;
    DmaDeviceDescription->Dma32BitAddresses = TRUE;
    DmaDeviceDescription->InterfaceType = PCIBus;
    DmaDeviceDescription->MaximumLength = 0xFFFFFFFF;

    return STATUS_SUCCESS;
}

//
// Interseção de uma faixa do cliente com uma faixa do pino de host: devolve, entre os formatos de dispositivo
// do endpoint, o de melhor qualidade que cabe nas duas (mais bits, depois mais taxa). O formato sai como
// WAVEFORMATEXTENSIBLE com a máscara de canais da tabela: a interseção padrão do PortCls não sabe a máscara de
// um formato de mais de dois canais (7.1 = 0x63F), e o Windows não monta o formato do endpoint sem ela.
//
STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::DataRangeIntersection(
    _In_  ULONG         PinId,
    _In_  PKSDATARANGE  ClientDataRange,
    _In_  PKSDATARANGE  MyDataRange,
    _In_  ULONG         OutputBufferLength,
    _Out_writes_bytes_to_opt_(OutputBufferLength, *ResultantFormatLength)
          PVOID         ResultantFormat,
    _Out_ PULONG        ResultantFormatLength)
{
    PAGED_CODE();

    if (PinId != HostPin() ||
        !IsEqualGUIDAligned(ClientDataRange->Specifier, KSDATAFORMAT_SPECIFIER_WAVEFORMATEX) ||
        ClientDataRange->FormatSize < sizeof(KSDATARANGE_AUDIO) ||
        MyDataRange->FormatSize < sizeof(KSDATARANGE_AUDIO))
    {
        return STATUS_NOT_IMPLEMENTED;
    }

    // Só informa o tamanho do resultado, se for isso que o chamador quer.
    if (OutputBufferLength == 0)
    {
        *ResultantFormatLength = sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE);
        return STATUS_BUFFER_OVERFLOW;
    }
    if (OutputBufferLength < sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE))
    {
        return STATUS_BUFFER_TOO_SMALL;
    }

    const KSDATARANGE_AUDIO * client = reinterpret_cast<const KSDATARANGE_AUDIO *>(ClientDataRange);
    const KSDATARANGE_AUDIO * mine = reinterpret_cast<const KSDATARANGE_AUDIO *>(MyDataRange);

    // Subtipo igual ao da faixa do pino (GUID nulo no cliente é curinga). Há uma faixa por número de canais:
    // só casa com a mesma.
    if ((!IsEqualGUIDAligned(client->DataRange.SubFormat, GUID_NULL) &&
         !IsEqualGUIDAligned(client->DataRange.SubFormat, mine->DataRange.SubFormat)) ||
        client->MaximumChannels != mine->MaximumChannels)
    {
        return STATUS_NO_MATCH;
    }

    // Faixa comum aos dois lados.
    const ULONG minBits = max(client->MinimumBitsPerSample, mine->MinimumBitsPerSample);
    const ULONG maxBits = min(client->MaximumBitsPerSample, mine->MaximumBitsPerSample);
    const ULONG minRate = max(client->MinimumSampleFrequency, mine->MinimumSampleFrequency);
    const ULONG maxRate = min(client->MaximumSampleFrequency, mine->MaximumSampleFrequency);

    const KSDATAFORMAT_WAVEFORMATEXTENSIBLE * best = NULL;
    ULONG bestBits = 0;
    ULONG bestRate = 0;
    const HOST_PIN_FORMATS & host = m_pEndpoint->Host;

    for (ULONG i = 0; i < host.FormatCount; i++)
    {
        const KSDATAFORMAT_WAVEFORMATEXTENSIBLE & fmt = host.Formats[i];
        const ULONG bits = fmt.WaveFormatExt.Format.wBitsPerSample;
        const ULONG rate = fmt.WaveFormatExt.Format.nSamplesPerSec;

        if (!IsEqualGUIDAligned(fmt.DataFormat.SubFormat, mine->DataRange.SubFormat) ||
            static_cast<ULONG>(fmt.WaveFormatExt.Format.nChannels) != mine->MaximumChannels ||
            bits < minBits || bits > maxBits || rate < minRate || rate > maxRate)
        {
            continue;
        }

        if (best == NULL || bits > bestBits || (bits == bestBits && rate > bestRate))
        {
            best = &fmt;
            bestBits = bits;
            bestRate = rate;
        }
    }

    if (best == NULL)
    {
        return STATUS_NO_MATCH;
    }

    RtlCopyMemory(ResultantFormat, best, sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE));
    static_cast<PKSDATAFORMAT>(ResultantFormat)->SampleSize = best->WaveFormatExt.Format.nBlockAlign;
    *ResultantFormatLength = sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE);

    return STATUS_SUCCESS;
}

//
// Modos de processamento de sinal. O driver não processa nada, então todos os modos
// do endpoint valem para o pino de stream; a ponte não tem modos.
//
STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::GetModes(
    _In_                                        ULONG   Pin,
    _Out_writes_opt_(*NumSignalProcessingModes) GUID *  SignalProcessingModes,
    _Inout_                                     ULONG * NumSignalProcessingModes)
{
    PAGED_CODE();

    if (Pin >= m_pEndpoint->WaveDesc->PinCount)
    {
        return STATUS_INVALID_PARAMETER;
    }
    if (Pin != HostPin())
    {
        return STATUS_NOT_SUPPORTED;
    }

    ULONG count = m_pEndpoint->Host.ModeCount;

    if (SignalProcessingModes != NULL)
    {
        if (*NumSignalProcessingModes < count)
        {
            *NumSignalProcessingModes = count;
            return STATUS_BUFFER_TOO_SMALL;
        }

        for (ULONG i = 0; i < count; i++)
        {
            SignalProcessingModes[i] = m_pEndpoint->Host.Modes[i].Mode;
        }
    }

    *NumSignalProcessingModes = count;
    return STATUS_SUCCESS;
}

//
// Extrai o modo de processamento de sinal da lista de atributos (KSMULTIPLE_ITEM)
// que acompanha um formato. Sem o atributo, vale o modo padrão.
//
static NTSTATUS GetSignalProcessingMode(
    _In_ const KSMULTIPLE_ITEM *    Attributes,
    _In_ size_t                     Size,
    _Out_ GUID *                    Mode)
{
    PAGED_CODE();

    *Mode = AUDIO_SIGNALPROCESSINGMODE_DEFAULT;

    if (Size < sizeof(KSMULTIPLE_ITEM))
    {
        return STATUS_INVALID_PARAMETER;
    }

    size_t remaining = Size - sizeof(KSMULTIPLE_ITEM);
    const KSATTRIBUTE * attribute = reinterpret_cast<const KSATTRIBUTE *>(Attributes + 1);

    for (ULONG i = 0; i < Attributes->Count; i++)
    {
        if (remaining < sizeof(KSATTRIBUTE))
        {
            return STATUS_INVALID_PARAMETER;
        }

        if (attribute->Attribute != KSATTRIBUTEID_AUDIOSIGNALPROCESSING_MODE ||
            attribute->Size != sizeof(KSATTRIBUTE_AUDIOSIGNALPROCESSING_MODE) ||
            remaining < sizeof(KSATTRIBUTE_AUDIOSIGNALPROCESSING_MODE))
        {
            return STATUS_NOT_SUPPORTED;
        }

        *Mode = reinterpret_cast<const KSATTRIBUTE_AUDIOSIGNALPROCESSING_MODE *>(attribute)->SignalProcessingMode;

        // Próximo atributo (alinhado a 8 bytes).
        size_t step = (attribute->Size + FILE_QUAD_ALIGNMENT) & ~(size_t)FILE_QUAD_ALIGNMENT;
        if (step > remaining)
        {
            return STATUS_INVALID_PARAMETER;
        }
        attribute = reinterpret_cast<const KSATTRIBUTE *>(reinterpret_cast<const BYTE *>(attribute) + step);
        remaining -= step;
    }

    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportWaveRT::NewStream(
    _Out_ PMINIPORTWAVERTSTREAM *   OutStream,
    _In_  PPORTWAVERTSTREAM         PortStream,
    _In_  ULONG                     Pin,
    _In_  BOOLEAN                   Capture,
    _In_  PKSDATAFORMAT             DataFormat)
{
    PAGED_CODE();

    *OutStream = NULL;

    if (Pin != HostPin() || Capture != m_pEndpoint->Capture)
    {
        return STATUS_INVALID_PARAMETER;
    }

    NTSTATUS status = IsFormatSupported(DataFormat);
    if (!NT_SUCCESS(status))
    {
        return status;
    }

    // O pino de host aceita uma instância.
    if (InterlockedIncrement(&m_Streams) > 1)
    {
        InterlockedDecrement(&m_Streams);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    CMiniportWaveRTStream * stream = new (RESSOA_POOLTAG) CMiniportWaveRTStream(NULL);
    if (stream == NULL)
    {
        InterlockedDecrement(&m_Streams);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    // Daqui em diante o stream é dono da vaga: o destrutor chama StreamClosed.
    stream->AddRef();
    status = stream->Init(this, PortStream, Capture, m_pEndpoint->Kind, DataFormat);
    if (NT_SUCCESS(status))
    {
        *OutStream = PMINIPORTWAVERTSTREAM(stream);
        (*OutStream)->AddRef();
    }
    stream->Release();

    return status;
}

VOID CMiniportWaveRT::StreamClosed()
{
    PAGED_CODE();

    InterlockedDecrement(&m_Streams);
}

//
// O formato proposto tem de bater com um dos formatos de dispositivo do endpoint.
//
NTSTATUS CMiniportWaveRT::IsFormatSupported(_In_ PKSDATAFORMAT DataFormat)
{
    PAGED_CODE();

    if (DataFormat->FormatSize < sizeof(KSDATAFORMAT_WAVEFORMATEX))
    {
        return STATUS_INVALID_PARAMETER;
    }

    PWAVEFORMATEX wfx = reinterpret_cast<PWAVEFORMATEX>(DataFormat + 1);

    if (wfx->wFormatTag == WAVE_FORMAT_EXTENSIBLE &&
        (DataFormat->FormatSize < sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE) ||
         wfx->cbSize < sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX)))
    {
        return STATUS_INVALID_PARAMETER;
    }

    const HOST_PIN_FORMATS & host = m_pEndpoint->Host;

    for (ULONG i = 0; i < host.FormatCount; i++)
    {
        const KSDATAFORMAT_WAVEFORMATEXTENSIBLE & fmt = host.Formats[i];

        if (!IsEqualGUIDAligned(fmt.DataFormat.MajorFormat, DataFormat->MajorFormat) ||
            !IsEqualGUIDAligned(fmt.DataFormat.SubFormat, DataFormat->SubFormat) ||
            !IsEqualGUIDAligned(fmt.DataFormat.Specifier, DataFormat->Specifier))
        {
            continue;
        }

        if (wfx->wFormatTag != WAVE_FORMAT_EXTENSIBLE &&
            wfx->wFormatTag != EXTRACT_WAVEFORMATEX_ID(&fmt.WaveFormatExt.SubFormat))
        {
            continue;
        }

        if (wfx->nChannels != fmt.WaveFormatExt.Format.nChannels ||
            wfx->nSamplesPerSec != fmt.WaveFormatExt.Format.nSamplesPerSec ||
            wfx->nBlockAlign != fmt.WaveFormatExt.Format.nBlockAlign ||
            wfx->wBitsPerSample != fmt.WaveFormatExt.Format.wBitsPerSample)
        {
            continue;
        }

        if (wfx->wFormatTag != WAVE_FORMAT_EXTENSIBLE)
        {
            return STATUS_SUCCESS;
        }

        PWAVEFORMATEXTENSIBLE ext = reinterpret_cast<PWAVEFORMATEXTENSIBLE>(wfx);

        if (ext->Samples.wValidBitsPerSample == fmt.WaveFormatExt.Samples.wValidBitsPerSample &&
            ext->dwChannelMask == fmt.WaveFormatExt.dwChannelMask &&
            IsEqualGUIDAligned(ext->SubFormat, fmt.WaveFormatExt.SubFormat))
        {
            return STATUS_SUCCESS;
        }
    }

    return STATUS_NO_MATCH;
}

//
// KSPROPERTY_PIN_PROPOSEDATAFORMAT (SET): o cliente propõe um formato; devolve se serve.
//
NTSTATUS CMiniportWaveRT::PropertyHandlerProposedFormat(_In_ PPCPROPERTY_REQUEST PropertyRequest)
{
    PAGED_CODE();

    if (PropertyRequest->InstanceSize < (sizeof(KSP_PIN) - RTL_SIZEOF_THROUGH_FIELD(KSP_PIN, Property)))
    {
        return STATUS_INVALID_PARAMETER;
    }

    PKSP_PIN kspPin = CONTAINING_RECORD(PropertyRequest->Instance, KSP_PIN, PinId);

    if (kspPin->PinId >= m_pEndpoint->WaveDesc->PinCount)
    {
        return STATUS_INVALID_PARAMETER;
    }
    if (kspPin->PinId != HostPin())
    {
        return STATUS_NOT_SUPPORTED;            // a ponte não negocia formato
    }

    if (PropertyRequest->Verb & KSPROPERTY_TYPE_BASICSUPPORT)
    {
        return PropertyHandler_BasicSupport(PropertyRequest, PropertyRequest->PropertyItem->Flags);
    }

    if (PropertyRequest->ValueSize == 0)
    {
        PropertyRequest->ValueSize = sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE);
        return STATUS_BUFFER_OVERFLOW;
    }
    if (PropertyRequest->ValueSize < sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE))
    {
        return STATUS_BUFFER_TOO_SMALL;
    }

    if (PropertyRequest->Verb & KSPROPERTY_TYPE_SET)
    {
        return IsFormatSupported(static_cast<PKSDATAFORMAT>(PropertyRequest->Value));
    }

    return STATUS_INVALID_DEVICE_REQUEST;
}

//
// KSPROPERTY_PIN_PROPOSEDATAFORMAT2 (GET): devolve o formato padrão do modo pedido.
//
NTSTATUS CMiniportWaveRT::PropertyHandlerProposedFormat2(_In_ PPCPROPERTY_REQUEST PropertyRequest)
{
    PAGED_CODE();

    if (PropertyRequest->InstanceSize < (sizeof(KSP_PIN) - RTL_SIZEOF_THROUGH_FIELD(KSP_PIN, Property)))
    {
        return STATUS_INVALID_PARAMETER;
    }

    PKSP_PIN kspPin = CONTAINING_RECORD(PropertyRequest->Instance, KSP_PIN, PinId);

    if (kspPin->PinId >= m_pEndpoint->WaveDesc->PinCount)
    {
        return STATUS_INVALID_PARAMETER;
    }
    if (kspPin->PinId != HostPin())
    {
        return STATUS_NOT_SUPPORTED;
    }

    if (PropertyRequest->Verb & KSPROPERTY_TYPE_BASICSUPPORT)
    {
        return PropertyHandler_BasicSupport(PropertyRequest, PropertyRequest->PropertyItem->Flags);
    }

    // A lista de atributos (com o modo pedido) vem logo depois do KSP_PIN.
    PKSMULTIPLE_ITEM items = reinterpret_cast<PKSMULTIPLE_ITEM>(kspPin + 1);
    size_t itemsSize = (reinterpret_cast<PBYTE>(PropertyRequest->Instance) + PropertyRequest->InstanceSize) - reinterpret_cast<PBYTE>(items);

    GUID mode;
    NTSTATUS status = GetSignalProcessingMode(items, itemsSize, &mode);
    if (!NT_SUCCESS(status))
    {
        return status;
    }

    const MODE_AND_DEFAULT_FORMAT * found = NULL;
    for (ULONG i = 0; i < m_pEndpoint->Host.ModeCount; i++)
    {
        if (IsEqualGUIDAligned(m_pEndpoint->Host.Modes[i].Mode, mode))
        {
            found = &m_pEndpoint->Host.Modes[i];
            break;
        }
    }
    if (found == NULL || found->DefaultFormat == NULL)
    {
        return STATUS_NOT_SUPPORTED;
    }

    // Saída: o formato padrão (alinhado a 8 bytes) seguido da mesma lista de atributos.
    ULONG formatSize = (found->DefaultFormat->FormatSize + 7) & ~7UL;
    ULONG total;
    if (itemsSize > MAXULONG || !NT_SUCCESS(RtlULongAdd(formatSize, (ULONG)itemsSize, &total)))
    {
        return STATUS_INVALID_PARAMETER;
    }

    if (PropertyRequest->ValueSize == 0)
    {
        PropertyRequest->ValueSize = total;
        return STATUS_BUFFER_OVERFLOW;
    }
    if (PropertyRequest->ValueSize < total)
    {
        return STATUS_BUFFER_TOO_SMALL;
    }
    if ((PropertyRequest->Verb & KSPROPERTY_TYPE_GET) == 0)
    {
        return STATUS_INVALID_DEVICE_REQUEST;
    }

    RtlCopyMemory(PropertyRequest->Value, found->DefaultFormat, found->DefaultFormat->FormatSize);
    static_cast<PKSDATAFORMAT>(PropertyRequest->Value)->Flags = KSDATAFORMAT_ATTRIBUTES;
    RtlCopyMemory(static_cast<PBYTE>(PropertyRequest->Value) + formatSize, items, itemsSize);

    PropertyRequest->ValueSize = total;
    return STATUS_SUCCESS;
}

NTSTATUS PropertyHandler_WaveFilter(_In_ PPCPROPERTY_REQUEST PropertyRequest)
{
    PAGED_CODE();

    if (PropertyRequest->MajorTarget == NULL ||
        !IsEqualGUIDAligned(*PropertyRequest->PropertyItem->Set, KSPROPSETID_Pin))
    {
        return STATUS_INVALID_DEVICE_REQUEST;
    }

    CMiniportWaveRT * miniport = static_cast<CMiniportWaveRT *>(static_cast<PMINIPORTWAVERT>(PropertyRequest->MajorTarget));
    NTSTATUS status;

    miniport->AddRef();

    switch (PropertyRequest->PropertyItem->Id)
    {
    case KSPROPERTY_PIN_PROPOSEDATAFORMAT:
        status = miniport->PropertyHandlerProposedFormat(PropertyRequest);
        break;
    case KSPROPERTY_PIN_PROPOSEDATAFORMAT2:
        status = miniport->PropertyHandlerProposedFormat2(PropertyRequest);
        break;
    default:
        status = STATUS_INVALID_DEVICE_REQUEST;
        break;
    }

    miniport->Release();

    return status;
}
