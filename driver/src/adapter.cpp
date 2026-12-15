/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    adapter.cpp

Abstract:

    DriverEntry, AddDevice e StartDevice. O driver é WDM puro sobre o PortCls: no
    StartDevice registra, para cada endpoint de g_Endpoints, o filtro wave, o filtro de
    topologia e a conexão física entre as pontes. Não há recursos de hardware.

    Base: adapter.cpp do SimpleAudioSample, sem KMDF, sem estado de mixer e sem
    gerenciamento de energia próprio (o PortCls cuida das transições de energia).
--*/

#include "ressoa.h"
#include "cable.h"

DRIVER_ADD_DEVICE AddDevice;

//=============================================================================
#pragma code_seg("PAGE")

//
// Cria a porta, liga ao miniport e registra o subdispositivo (a interface do INF
// com a referência Name). Devolve o IUnknown da porta para a conexão física.
//
static NTSTATUS RegisterSubdevice(
    _In_    PDEVICE_OBJECT  DeviceObject,
    _In_    PIRP            Irp,
    _In_    PRESOURCELIST   ResourceList,
    _In_    PCWSTR          Name,
    _In_    REFCLSID        PortClass,
    _In_    PUNKNOWN        Miniport,
    _Out_   PUNKNOWN *      PortUnknown)
{
    PAGED_CODE();

    PPORT port = NULL;

    *PortUnknown = NULL;

    NTSTATUS status = PcNewPort(&port, PortClass);
    if (!NT_SUCCESS(status))
    {
        return status;
    }

    status = port->Init(DeviceObject, Irp, Miniport, NULL, ResourceList);
    if (NT_SUCCESS(status))
    {
        status = PcRegisterSubdevice(DeviceObject, const_cast<PWCHAR>(Name), port);
    }
    if (NT_SUCCESS(status))
    {
        status = port->QueryInterface(IID_IUnknown, reinterpret_cast<PVOID *>(PortUnknown));
    }

    port->Release();
    return status;
}

static NTSTATUS InstallEndpoint(
    _In_ PDEVICE_OBJECT     DeviceObject,
    _In_ PIRP               Irp,
    _In_ PRESOURCELIST      ResourceList,
    _In_ const ENDPOINT *   Endpoint)
{
    PAGED_CODE();

    PUNKNOWN waveMiniport = NULL;
    PUNKNOWN topoMiniport = NULL;
    PUNKNOWN wavePort = NULL;
    PUNKNOWN topoPort = NULL;

    NTSTATUS status = CreateMiniportWaveRT(&waveMiniport, Endpoint);

    if (NT_SUCCESS(status))
    {
        status = CreateMiniportTopology(&topoMiniport, Endpoint);
    }
    if (NT_SUCCESS(status))
    {
        status = RegisterSubdevice(DeviceObject, Irp, ResourceList, Endpoint->WaveName, CLSID_PortWaveRT, waveMiniport, &wavePort);
    }
    if (NT_SUCCESS(status))
    {
        status = RegisterSubdevice(DeviceObject, Irp, ResourceList, Endpoint->TopoName, CLSID_PortTopology, topoMiniport, &topoPort);
    }
    if (NT_SUCCESS(status))
    {
        // Liga as pontes: render = wave -> topologia; captura = topologia -> wave.
        status = Endpoint->Capture
            ? PcRegisterPhysicalConnection(DeviceObject, topoPort, RA_TOPO_CAPTURE_BRIDGE, wavePort, RA_WAVE_CAPTURE_BRIDGE)
            : PcRegisterPhysicalConnection(DeviceObject, wavePort, RA_WAVE_RENDER_BRIDGE, topoPort, RA_TOPO_RENDER_IN);
    }

    if (!NT_SUCCESS(status))
    {
        DPF(D_ERROR, ("InstallEndpoint %S failed, 0x%x", Endpoint->WaveName, status));
    }

    // O PortCls guarda as próprias referências dos subdispositivos registrados.
    SAFE_RELEASE(topoPort);
    SAFE_RELEASE(wavePort);
    SAFE_RELEASE(topoMiniport);
    SAFE_RELEASE(waveMiniport);

    return status;
}

static NTSTATUS StartDevice(
    _In_ PDEVICE_OBJECT DeviceObject,
    _In_ PIRP           Irp,
    _In_ PRESOURCELIST  ResourceList)
{
    PAGED_CODE();

    for (ULONG i = 0; i < g_EndpointCount; i++)
    {
        NTSTATUS status = InstallEndpoint(DeviceObject, Irp, ResourceList, &g_Endpoints[i]);
        if (!NT_SUCCESS(status))
        {
            return status;
        }
    }

    return STATUS_SUCCESS;
}

NTSTATUS AddDevice(
    _In_ PDRIVER_OBJECT DriverObject,
    _In_ PDEVICE_OBJECT PhysicalDeviceObject)
{
    PAGED_CODE();

    // Dois subdispositivos (wave e topologia) por endpoint.
    return PcAddAdapterDevice(
        DriverObject,
        PhysicalDeviceObject,
        PCPFNSTARTDEVICE(StartDevice),
        g_EndpointCount * 2,
        0);
}

//=============================================================================
#pragma code_seg("INIT")

extern "C" DRIVER_INITIALIZE DriverEntry;

extern "C" NTSTATUS DriverEntry(
    _In_ PDRIVER_OBJECT     DriverObject,
    _In_ PUNICODE_STRING    RegistryPathName)
{
    CableInit();

    return PcInitializeAdapterDriver(DriverObject, RegistryPathName, AddDevice);
}
