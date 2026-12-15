/*++

Ressoa Audio - driver de áudio virtual do Ressoa (WaveRT).
Derivado do exemplo SimpleAudioSample da Microsoft (MS-PL, ver THIRD_PARTY_NOTICES.md).

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    ressoa.h

Abstract:

    Definições comuns: tags, depuração, descrição de endpoints (par wave+topologia).
--*/

#pragma once

#include <portcls.h>
#include <stdunk.h>
#include <ksdebug.h>
#include <ntstrsafe.h>
#include <ntintsafe.h>

//
// Tag única de pool (aparece como "RSSA" no depurador).
//
#define RESSOA_POOLTAG      'ASSR'

//
// Depuração: só existe em build Debug (DBG); em Release os DPF somem.
//
#define STR_MODULENAME      "RessoaAudio: "
#define D_ERROR             DEBUGLVL_ERROR
// O _DbgPrintF compara o nível com a constante DEBUG_LEVEL (aviso C4127 de condição constante).
#define DPF(Level, Strings) __pragma(warning(suppress : 4127)) _DbgPrintF(Level, Strings)

#define SAFE_RELEASE(p)     { if (p) { (p)->Release(); (p) = nullptr; } }

#define JACKDESC_RGB(r, g, b) \
    ((COLORREF)(((r) << 16) | ((g) << 8) | (b)))

//
// Operadores new/delete: todo objeto sai do pool não paginável NX, com a tag do driver.
//
PVOID operator new(size_t size, ULONG tag);
void __cdecl operator delete(PVOID p, size_t size);

//
// O que o endpoint faz com o som que recebe ou entrega.
//
typedef enum
{
    EndpointDiscard,        // saída que só descarta (o motor lê pelo loopback do Windows)
    EndpointCableIn,        // saída "entrada do motor": o que toca vai para o cabo
    EndpointCableOut        // captura "Ressoa Microfone": entrega o que está no cabo
} ENDPOINT_KIND;

//
// Pinos dos filtros (a ordem é a das tabelas de endpoints.cpp).
//   wave render:   0 = host (stream), 1 = bridge     topologia render:  0 = entrada, 1 = alto-falante
//   wave captura:  0 = bridge, 1 = host (stream)     topologia captura: 0 = microfone, 1 = bridge
//
#define RA_WAVE_RENDER_HOST     0
#define RA_WAVE_RENDER_BRIDGE   1
#define RA_WAVE_CAPTURE_BRIDGE  0
#define RA_WAVE_CAPTURE_HOST    1
#define RA_TOPO_RENDER_IN       0
#define RA_TOPO_RENDER_JACK     1
#define RA_TOPO_CAPTURE_JACK    0
#define RA_TOPO_CAPTURE_BRIDGE  1

//
// Formatos e modos de um pino de stream (host).
//
typedef struct _MODE_AND_DEFAULT_FORMAT
{
    GUID            Mode;
    KSDATAFORMAT *  DefaultFormat;
} MODE_AND_DEFAULT_FORMAT;

typedef struct _HOST_PIN_FORMATS
{
    KSDATAFORMAT_WAVEFORMATEXTENSIBLE * Formats;        // formatos de dispositivo aceitos
    ULONG                               FormatCount;
    MODE_AND_DEFAULT_FORMAT *           Modes;          // modos de processamento de sinal
    ULONG                               ModeCount;
} HOST_PIN_FORMATS;

//
// Um endpoint = filtro wave + filtro de topologia, registrados no PortCls.
// WaveName e TopoName são as referências de interface do INF (AddInterface).
//
typedef struct _ENDPOINT
{
    PCWSTR                  WaveName;
    PCFILTER_DESCRIPTOR *   WaveDesc;
    HOST_PIN_FORMATS        Host;

    PCWSTR                  TopoName;
    PCFILTER_DESCRIPTOR *   TopoDesc;
    ULONG                   JackPin;        // pino da topologia que carrega a descrição de jack
    PKSJACK_DESCRIPTION     Jack;

    BOOLEAN                 Capture;
    ENDPOINT_KIND           Kind;
} ENDPOINT;

extern ENDPOINT         g_Endpoints[];
extern const ULONG      g_EndpointCount;

//
// Criação dos miniports.
//
NTSTATUS CreateMiniportWaveRT(_Out_ PUNKNOWN * Unknown, _In_ const ENDPOINT * Endpoint);
NTSTATUS CreateMiniportTopology(_Out_ PUNKNOWN * Unknown, _In_ const ENDPOINT * Endpoint);

//
// Handlers de propriedade dos filtros e resposta padrão a BASICSUPPORT.
//
NTSTATUS PropertyHandler_WaveFilter(_In_ PPCPROPERTY_REQUEST PropertyRequest);
NTSTATUS PropertyHandler_TopologyFilter(_In_ PPCPROPERTY_REQUEST PropertyRequest);
NTSTATUS PropertyHandler_BasicSupport(_In_ PPCPROPERTY_REQUEST PropertyRequest, _In_ ULONG Flags);
