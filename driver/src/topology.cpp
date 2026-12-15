/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    topology.cpp

Abstract:

    Miniport de topologia: um por endpoint. Só dois pinos e a descrição de jack
    (KSPROPSETID_Jack), que diz ao Windows o formato do alto-falante/microfone.
    Sem nós de volume/mudo/medidor: o volume do endpoint é o do próprio Windows.
    Base: mintopo.cpp do SimpleAudioSample.
--*/

#include "ressoa.h"

class CMiniportTopology :
    public IMiniportTopology,
    public CUnknown
{
public:
    DECLARE_STD_UNKNOWN();

    CMiniportTopology(_In_opt_ PUNKNOWN UnknownOuter, _In_ const ENDPOINT * Endpoint)
        : CUnknown(UnknownOuter), m_pEndpoint(Endpoint)
    {
    }

    ~CMiniportTopology() {}

    IMP_IMiniportTopology;

    NTSTATUS PropertyHandlerJack(_In_ PPCPROPERTY_REQUEST PropertyRequest);

private:
    const ENDPOINT * m_pEndpoint;
};

#pragma code_seg("PAGE")

NTSTATUS CreateMiniportTopology(_Out_ PUNKNOWN * Unknown, _In_ const ENDPOINT * Endpoint)
{
    PAGED_CODE();

    CMiniportTopology * obj = new (RESSOA_POOLTAG) CMiniportTopology(NULL, Endpoint);
    if (obj == NULL)
    {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    obj->AddRef();
    *Unknown = PUNKNOWN(PMINIPORTTOPOLOGY(obj));
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportTopology::NonDelegatingQueryInterface(
    _In_ REFIID             Interface,
    _COM_Outptr_ PVOID *    Object)
{
    PAGED_CODE();

    if (IsEqualGUIDAligned(Interface, IID_IUnknown))
    {
        *Object = PVOID(PUNKNOWN(PMINIPORTTOPOLOGY(this)));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniport))
    {
        *Object = PVOID(PMINIPORT(this));
    }
    else if (IsEqualGUIDAligned(Interface, IID_IMiniportTopology))
    {
        *Object = PVOID(PMINIPORTTOPOLOGY(this));
    }
    else
    {
        *Object = NULL;
        return STATUS_INVALID_PARAMETER;
    }

    PUNKNOWN(*Object)->AddRef();
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportTopology::GetDescription(_Out_ PPCFILTER_DESCRIPTOR * OutFilterDescriptor)
{
    PAGED_CODE();

    *OutFilterDescriptor = m_pEndpoint->TopoDesc;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) CMiniportTopology::DataRangeIntersection(
    _In_  ULONG         PinId,
    _In_  PKSDATARANGE  DataRange,
    _In_  PKSDATARANGE  MatchingDataRange,
    _In_  ULONG         OutputBufferLength,
    _Out_writes_bytes_to_opt_(OutputBufferLength, *ResultantFormatLength)
          PVOID         ResultantFormat,
    _Out_ PULONG        ResultantFormatLength)
{
    UNREFERENCED_PARAMETER(PinId);
    UNREFERENCED_PARAMETER(DataRange);
    UNREFERENCED_PARAMETER(MatchingDataRange);
    UNREFERENCED_PARAMETER(OutputBufferLength);
    UNREFERENCED_PARAMETER(ResultantFormat);
    UNREFERENCED_PARAMETER(ResultantFormatLength);
    PAGED_CODE();

    return STATUS_NOT_IMPLEMENTED;                  // pinos de ponte analógica: nada a negociar
}

STDMETHODIMP_(NTSTATUS) CMiniportTopology::Init(
    _In_ PUNKNOWN       UnknownAdapter,
    _In_ PRESOURCELIST  ResourceList,
    _In_ PPORTTOPOLOGY  Port)
{
    UNREFERENCED_PARAMETER(UnknownAdapter);
    UNREFERENCED_PARAMETER(ResourceList);
    UNREFERENCED_PARAMETER(Port);
    PAGED_CODE();

    return STATUS_SUCCESS;
}

//
// KSPROPERTY_JACK_DESCRIPTION e KSPROPERTY_JACK_DESCRIPTION2 (GET), no pino do jack.
//
NTSTATUS CMiniportTopology::PropertyHandlerJack(_In_ PPCPROPERTY_REQUEST PropertyRequest)
{
    PAGED_CODE();

    if (PropertyRequest->InstanceSize < sizeof(ULONG) ||
        *static_cast<PULONG>(PropertyRequest->Instance) != m_pEndpoint->JackPin)
    {
        return STATUS_INVALID_DEVICE_REQUEST;
    }

    if (PropertyRequest->Verb & KSPROPERTY_TYPE_BASICSUPPORT)
    {
        return PropertyHandler_BasicSupport(PropertyRequest, KSPROPERTY_TYPE_BASICSUPPORT | KSPROPERTY_TYPE_GET);
    }

    BOOLEAN version2 = (PropertyRequest->PropertyItem->Id == KSPROPERTY_JACK_DESCRIPTION2);
    ULONG needed = sizeof(KSMULTIPLE_ITEM) + (version2 ? sizeof(KSJACK_DESCRIPTION2) : sizeof(KSJACK_DESCRIPTION));

    if (PropertyRequest->ValueSize == 0)
    {
        PropertyRequest->ValueSize = needed;
        return STATUS_BUFFER_OVERFLOW;
    }
    if (PropertyRequest->ValueSize < needed)
    {
        return STATUS_BUFFER_TOO_SMALL;
    }
    if ((PropertyRequest->Verb & KSPROPERTY_TYPE_GET) == 0)
    {
        return STATUS_INVALID_DEVICE_REQUEST;
    }

    PKSMULTIPLE_ITEM item = static_cast<PKSMULTIPLE_ITEM>(PropertyRequest->Value);
    item->Size = needed;
    item->Count = 1;

    if (version2)
    {
        // Sem detecção de presença nem troca dinâmica de formato.
        RtlZeroMemory(item + 1, sizeof(KSJACK_DESCRIPTION2));
    }
    else
    {
        RtlCopyMemory(item + 1, m_pEndpoint->Jack, sizeof(KSJACK_DESCRIPTION));
    }

    PropertyRequest->ValueSize = needed;
    return STATUS_SUCCESS;
}

NTSTATUS PropertyHandler_TopologyFilter(_In_ PPCPROPERTY_REQUEST PropertyRequest)
{
    PAGED_CODE();

    if (PropertyRequest->MajorTarget == NULL)
    {
        return STATUS_INVALID_PARAMETER;
    }

    CMiniportTopology * miniport = static_cast<CMiniportTopology *>(static_cast<PMINIPORTTOPOLOGY>(PropertyRequest->MajorTarget));

    miniport->AddRef();
    NTSTATUS status = miniport->PropertyHandlerJack(PropertyRequest);
    miniport->Release();

    return status;
}
