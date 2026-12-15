/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    endpoints.cpp

Abstract:

    Tabela de endpoints (no padrão do sysvad) e as tabelas de formatos, pinos e filtros
    que eles usam. Base: speakerwavtable.h / micarraywavtable.h do SimpleAudioSample.

    Endpoint                                   Canais   Tipo             Papel (INF)
    ----------------------------------------   ------   --------------   -----------
    Ressoa Jogo                                7.1      descarta         2
    Ressoa Chat                                2        descarta         1
    Ressoa Mídia                               2        descarta         5
    Ressoa Aux                                 2        descarta         6
    Ressoa Microfone (entrada do motor)        2 / 1    escreve no cabo  3
    Ressoa Microfone (captura)                 2 / 1    lê do cabo       3

    O papel de cada endpoint é gravado pelo INF (RessoaAudio.inx); o driver não o usa.

    O pino de stream aceita float 32 e PCM 24/16 bits, a 48 kHz e 44,1 kHz. O formato
    padrão (o primeiro da tabela) é float 32, 48 kHz.
--*/

#define PUT_GUIDS_HERE

#include "ressoa.h"

#pragma code_seg()

//=============================================================================
// Pino de ponte (analógico) e atributo de modo de processamento de sinal
//=============================================================================

static KSDATARANGE BridgeDataRange[] =
{
    {
        sizeof(KSDATARANGE),
        0,
        0,
        0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO),
        STATICGUIDOF(KSDATAFORMAT_SUBTYPE_ANALOG),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_NONE)
    }
};

static PKSDATARANGE BridgeDataRangePointers[] =
{
    &BridgeDataRange[0]
};

// Os pinos de stream anunciam o atributo de modo (KSATTRIBUTEID_AUDIOSIGNALPROCESSING_MODE).
static KSATTRIBUTE ModeAttribute =
{
    sizeof(KSATTRIBUTE),
    0,
    STATICGUIDOF(KSATTRIBUTEID_AUDIOSIGNALPROCESSING_MODE),
};

static PKSATTRIBUTE ModeAttributes[] =
{
    &ModeAttribute,
};

static KSATTRIBUTE_LIST ModeAttributeList =
{
    SIZEOF_ARRAY(ModeAttributes),
    ModeAttributes,
};

//=============================================================================
// Formatos de dispositivo e modos
//=============================================================================

// Subtipo: PCM ou IEEE_FLOAT. Bits = largura do container = bits válidos.
#define WAVEFMT(Channels, Mask, Rate, Bits, Subtype)                                        \
    {                                                                                       \
        {                                                                                   \
            sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE),                                      \
            0,                                                                              \
            0,                                                                              \
            0,                                                                              \
            STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO),                                          \
            STATICGUIDOF(KSDATAFORMAT_SUBTYPE_##Subtype),                                   \
            STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)                               \
        },                                                                                  \
        {                                                                                   \
            {                                                                               \
                WAVE_FORMAT_EXTENSIBLE,                                                     \
                (Channels),                                                                 \
                (Rate),                                                                     \
                (Rate) * (Channels) * (Bits) / 8,                                           \
                (Channels) * (Bits) / 8,                                                    \
                (Bits),                                                                     \
                sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX)                         \
            },                                                                              \
            (Bits),                                                                         \
            (Mask),                                                                         \
            STATICGUIDOF(KSDATAFORMAT_SUBTYPE_##Subtype)                                    \
        }                                                                                   \
    }

// Todos os formatos de um número de canais; o primeiro é o padrão.
#define WAVEFMT_SET(Channels, Mask)                                                         \
    WAVEFMT(Channels, Mask, 48000, 32, IEEE_FLOAT),                                         \
    WAVEFMT(Channels, Mask, 48000, 24, PCM),                                                \
    WAVEFMT(Channels, Mask, 48000, 16, PCM),                                                \
    WAVEFMT(Channels, Mask, 44100, 32, IEEE_FLOAT),                                         \
    WAVEFMT(Channels, Mask, 44100, 24, PCM),                                                \
    WAVEFMT(Channels, Mask, 44100, 16, PCM)

static KSDATAFORMAT_WAVEFORMATEXTENSIBLE Formats71[] =
{
    WAVEFMT_SET(8, KSAUDIO_SPEAKER_7POINT1_SURROUND)
};

static KSDATAFORMAT_WAVEFORMATEXTENSIBLE FormatsStereo[] =
{
    WAVEFMT_SET(2, KSAUDIO_SPEAKER_STEREO)
};

static KSDATAFORMAT_WAVEFORMATEXTENSIBLE FormatsCable[] =
{
    WAVEFMT_SET(2, KSAUDIO_SPEAKER_STEREO),
    WAVEFMT_SET(1, KSAUDIO_SPEAKER_MONO)
};

// O driver não processa o sinal: os modos padrão e RAW valem igualmente, com o mesmo formato padrão.
#define MODES_OF(Formats)                                                                   \
    {                                                                                       \
        { STATIC_AUDIO_SIGNALPROCESSINGMODE_DEFAULT, &Formats[0].DataFormat },              \
        { STATIC_AUDIO_SIGNALPROCESSINGMODE_RAW,     &Formats[0].DataFormat }               \
    }

static MODE_AND_DEFAULT_FORMAT Modes71[] = MODES_OF(Formats71);
static MODE_AND_DEFAULT_FORMAT ModesStereo[] = MODES_OF(FormatsStereo);
static MODE_AND_DEFAULT_FORMAT ModesCable[] = MODES_OF(FormatsCable);

//=============================================================================
// Faixas de dados do pino de stream (uma por subtipo e número de canais)
//=============================================================================

#define AUDIO_RANGE(Channels, MinBits, MaxBits, Subtype)                                    \
    {                                                                                       \
        {                                                                                   \
            sizeof(KSDATARANGE_AUDIO),                                                      \
            KSDATARANGE_ATTRIBUTES,         /* a lista de atributos vem logo depois */      \
            0,                                                                              \
            0,                                                                              \
            STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO),                                          \
            STATICGUIDOF(KSDATAFORMAT_SUBTYPE_##Subtype),                                   \
            STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)                               \
        },                                                                                  \
        (Channels),                                                                         \
        (MinBits),                                                                          \
        (MaxBits),                                                                          \
        44100,                                                                              \
        48000                                                                               \
    }

#define RANGES_OF(Channels)                                                                 \
    AUDIO_RANGE(Channels, 16, 24, PCM),                                                     \
    AUDIO_RANGE(Channels, 32, 32, IEEE_FLOAT)

static KSDATARANGE_AUDIO Ranges71[] = { RANGES_OF(8) };
static KSDATARANGE_AUDIO RangesStereo[] = { RANGES_OF(2) };
static KSDATARANGE_AUDIO RangesCable[] = { RANGES_OF(2), RANGES_OF(1) };

// Cada faixa é seguida da lista de atributos.
#define RANGE_POINTERS(Ranges, I)                                                           \
    PKSDATARANGE(&Ranges[I]), PKSDATARANGE(&ModeAttributeList)

static PKSDATARANGE RangePointers71[] =
{
    RANGE_POINTERS(Ranges71, 0), RANGE_POINTERS(Ranges71, 1)
};

static PKSDATARANGE RangePointersStereo[] =
{
    RANGE_POINTERS(RangesStereo, 0), RANGE_POINTERS(RangesStereo, 1)
};

static PKSDATARANGE RangePointersCable[] =
{
    RANGE_POINTERS(RangesCable, 0), RANGE_POINTERS(RangesCable, 1),
    RANGE_POINTERS(RangesCable, 2), RANGE_POINTERS(RangesCable, 3)
};

//=============================================================================
// Filtros wave
//=============================================================================

// Pino de stream: uma instância.
#define STREAM_PIN(Pointers, Flow, Name)                                                    \
    {                                                                                       \
        1, 1, 0, NULL,                                                                      \
        {                                                                                   \
            0, NULL, 0, NULL,                                                               \
            SIZEOF_ARRAY(Pointers), Pointers,                                               \
            Flow, KSPIN_COMMUNICATION_SINK,                                                 \
            &KSCATEGORY_AUDIO, Name, 0                                                      \
        }                                                                                   \
    }

#define BRIDGE_PIN(Flow)                                                                    \
    {                                                                                       \
        0, 0, 0, NULL,                                                                      \
        {                                                                                   \
            0, NULL, 0, NULL,                                                               \
            SIZEOF_ARRAY(BridgeDataRangePointers), BridgeDataRangePointers,                 \
            Flow, KSPIN_COMMUNICATION_NONE,                                                 \
            &KSCATEGORY_AUDIO, NULL, 0                                                      \
        }                                                                                   \
    }

static PCPIN_DESCRIPTOR WaveRenderPins71[] =
{
    STREAM_PIN(RangePointers71, KSPIN_DATAFLOW_IN, NULL),
    BRIDGE_PIN(KSPIN_DATAFLOW_OUT)
};

static PCPIN_DESCRIPTOR WaveRenderPinsStereo[] =
{
    STREAM_PIN(RangePointersStereo, KSPIN_DATAFLOW_IN, NULL),
    BRIDGE_PIN(KSPIN_DATAFLOW_OUT)
};

static PCPIN_DESCRIPTOR WaveRenderPinsCable[] =
{
    STREAM_PIN(RangePointersCable, KSPIN_DATAFLOW_IN, NULL),
    BRIDGE_PIN(KSPIN_DATAFLOW_OUT)
};

static PCPIN_DESCRIPTOR WaveCapturePinsCable[] =
{
    BRIDGE_PIN(KSPIN_DATAFLOW_IN),
    STREAM_PIN(RangePointersCable, KSPIN_DATAFLOW_OUT, &KSAUDFNAME_RECORDING_CONTROL)
};

// Render: o pino de stream liga direto à ponte.
static PCCONNECTION_DESCRIPTOR WaveRenderConnections[] =
{
    { PCFILTER_NODE, RA_WAVE_RENDER_HOST, PCFILTER_NODE, RA_WAVE_RENDER_BRIDGE }
};

// Captura: ponte -> ADC -> pino de stream.
static PCNODE_DESCRIPTOR WaveCaptureNodes[] =
{
    { 0, NULL, &KSNODETYPE_ADC, NULL }
};

static PCCONNECTION_DESCRIPTOR WaveCaptureConnections[] =
{
    { PCFILTER_NODE, RA_WAVE_CAPTURE_BRIDGE, 0, 1 },
    { 0, 0, PCFILTER_NODE, RA_WAVE_CAPTURE_HOST }
};

// Propriedades do filtro: negociação do formato proposto.
static PCPROPERTY_ITEM WaveFilterProperties[] =
{
    {
        &KSPROPSETID_Pin,
        KSPROPERTY_PIN_PROPOSEDATAFORMAT,
        KSPROPERTY_TYPE_SET | KSPROPERTY_TYPE_BASICSUPPORT,
        PropertyHandler_WaveFilter
    },
    {
        &KSPROPSETID_Pin,
        KSPROPERTY_PIN_PROPOSEDATAFORMAT2,
        KSPROPERTY_TYPE_GET | KSPROPERTY_TYPE_BASICSUPPORT,
        PropertyHandler_WaveFilter
    }
};

DEFINE_PCAUTOMATION_TABLE_PROP(WaveFilterAutomation, WaveFilterProperties);

#define WAVE_FILTER(Pins, NodeCount, Nodes, Connections)                                    \
    {                                                                                       \
        0,                                                                                  \
        &WaveFilterAutomation,                                                              \
        sizeof(PCPIN_DESCRIPTOR),                                                           \
        SIZEOF_ARRAY(Pins),                                                                 \
        Pins,                                                                               \
        sizeof(PCNODE_DESCRIPTOR),                                                          \
        NodeCount,                                                                          \
        Nodes,                                                                              \
        SIZEOF_ARRAY(Connections),                                                          \
        Connections,                                                                        \
        0,                                                                                  \
        NULL                                                                                \
    }

static PCFILTER_DESCRIPTOR WaveFilterRender71 = WAVE_FILTER(WaveRenderPins71, 0, NULL, WaveRenderConnections);
static PCFILTER_DESCRIPTOR WaveFilterRenderStereo = WAVE_FILTER(WaveRenderPinsStereo, 0, NULL, WaveRenderConnections);
static PCFILTER_DESCRIPTOR WaveFilterRenderCable = WAVE_FILTER(WaveRenderPinsCable, 0, NULL, WaveRenderConnections);
static PCFILTER_DESCRIPTOR WaveFilterCaptureCable =
    WAVE_FILTER(WaveCapturePinsCable, SIZEOF_ARRAY(WaveCaptureNodes), WaveCaptureNodes, WaveCaptureConnections);

//=============================================================================
// Filtros de topologia (sem nós: só os dois pinos e a descrição de jack)
//=============================================================================

static KSDATARANGE TopoBridgeDataRange[] =
{
    {
        sizeof(KSDATARANGE),
        0,
        0,
        0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO),
        STATICGUIDOF(KSDATAFORMAT_SUBTYPE_ANALOG),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_NONE)
    }
};

static PKSDATARANGE TopoBridgeDataRangePointers[] =
{
    &TopoBridgeDataRange[0]
};

#define TOPO_PIN(Flow, Category)                                                            \
    {                                                                                       \
        0, 0, 0, NULL,                                                                      \
        {                                                                                   \
            0, NULL, 0, NULL,                                                               \
            SIZEOF_ARRAY(TopoBridgeDataRangePointers), TopoBridgeDataRangePointers,         \
            Flow, KSPIN_COMMUNICATION_NONE,                                                 \
            Category, NULL, 0                                                               \
        }                                                                                   \
    }

static PCPIN_DESCRIPTOR TopoRenderPins[] =
{
    TOPO_PIN(KSPIN_DATAFLOW_IN, &KSCATEGORY_AUDIO),         // vem da ponte do filtro wave
    TOPO_PIN(KSPIN_DATAFLOW_OUT, &KSNODETYPE_SPEAKER)       // o alto-falante
};

static PCPIN_DESCRIPTOR TopoCapturePins[] =
{
    TOPO_PIN(KSPIN_DATAFLOW_IN, &KSNODETYPE_MICROPHONE),    // o microfone
    TOPO_PIN(KSPIN_DATAFLOW_OUT, &KSCATEGORY_AUDIO)         // vai para a ponte do filtro wave
};

static PCCONNECTION_DESCRIPTOR TopoConnections[] =
{
    { PCFILTER_NODE, 0, PCFILTER_NODE, 1 }
};

static PCPROPERTY_ITEM TopoFilterProperties[] =
{
    {
        &KSPROPSETID_Jack,
        KSPROPERTY_JACK_DESCRIPTION,
        KSPROPERTY_TYPE_GET | KSPROPERTY_TYPE_BASICSUPPORT,
        PropertyHandler_TopologyFilter
    },
    {
        &KSPROPSETID_Jack,
        KSPROPERTY_JACK_DESCRIPTION2,
        KSPROPERTY_TYPE_GET | KSPROPERTY_TYPE_BASICSUPPORT,
        PropertyHandler_TopologyFilter
    }
};

DEFINE_PCAUTOMATION_TABLE_PROP(TopoFilterAutomation, TopoFilterProperties);

#define TOPO_FILTER(Pins)                                                                   \
    {                                                                                       \
        0,                                                                                  \
        &TopoFilterAutomation,                                                              \
        sizeof(PCPIN_DESCRIPTOR),                                                           \
        SIZEOF_ARRAY(Pins),                                                                 \
        Pins,                                                                               \
        sizeof(PCNODE_DESCRIPTOR),                                                          \
        0,                                                                                  \
        NULL,                                                                               \
        SIZEOF_ARRAY(TopoConnections),                                                      \
        TopoConnections,                                                                    \
        0,                                                                                  \
        NULL                                                                                \
    }

static PCFILTER_DESCRIPTOR TopoFilterRender = TOPO_FILTER(TopoRenderPins);
static PCFILTER_DESCRIPTOR TopoFilterCapture = TOPO_FILTER(TopoCapturePins);

//
// Descrição de jack: diz ao Windows a configuração de alto-falantes do endpoint.
// Dispositivo integrado, sempre "conectado".
//
static KSJACK_DESCRIPTION JackStereo =
{
    KSAUDIO_SPEAKER_STEREO,
    JACKDESC_RGB(0xB3, 0xC9, 0x8C),
    eConnTypeUnknown,
    eGeoLocFront,
    eGenLocPrimaryBox,
    ePortConnIntegratedDevice,
    TRUE
};

static KSJACK_DESCRIPTION Jack71 =
{
    KSAUDIO_SPEAKER_7POINT1_SURROUND,
    JACKDESC_RGB(0xB3, 0xC9, 0x8C),
    eConnTypeUnknown,
    eGeoLocFront,
    eGenLocPrimaryBox,
    ePortConnIntegratedDevice,
    TRUE
};

static KSJACK_DESCRIPTION JackMic =
{
    0,                                      // sem máscara de canais para microfone
    0,
    eConnTypeUnknown,
    eGeoLocFront,
    eGenLocPrimaryBox,
    ePortConnIntegratedDevice,
    TRUE
};

//=============================================================================
// Endpoints. WaveName/TopoName são as referências de AddInterface do INF.
//=============================================================================

#define HOST_FORMATS(Formats, Modes)    { Formats, SIZEOF_ARRAY(Formats), Modes, SIZEOF_ARRAY(Modes) }

ENDPOINT g_Endpoints[] =
{
    // Ressoa Jogo (7.1)
    {
        L"WaveGame", &WaveFilterRender71, HOST_FORMATS(Formats71, Modes71),
        L"TopologyGame", &TopoFilterRender, RA_TOPO_RENDER_JACK, &Jack71,
        FALSE, EndpointDiscard
    },
    // Ressoa Chat
    {
        L"WaveChat", &WaveFilterRenderStereo, HOST_FORMATS(FormatsStereo, ModesStereo),
        L"TopologyChat", &TopoFilterRender, RA_TOPO_RENDER_JACK, &JackStereo,
        FALSE, EndpointDiscard
    },
    // Ressoa Mídia
    {
        L"WaveMedia", &WaveFilterRenderStereo, HOST_FORMATS(FormatsStereo, ModesStereo),
        L"TopologyMedia", &TopoFilterRender, RA_TOPO_RENDER_JACK, &JackStereo,
        FALSE, EndpointDiscard
    },
    // Ressoa Aux
    {
        L"WaveAux", &WaveFilterRenderStereo, HOST_FORMATS(FormatsStereo, ModesStereo),
        L"TopologyAux", &TopoFilterRender, RA_TOPO_RENDER_JACK, &JackStereo,
        FALSE, EndpointDiscard
    },
    // Ressoa Microfone (entrada do motor): o que toca aqui sai na captura
    {
        L"WaveMicIn", &WaveFilterRenderCable, HOST_FORMATS(FormatsCable, ModesCable),
        L"TopologyMicIn", &TopoFilterRender, RA_TOPO_RENDER_JACK, &JackStereo,
        FALSE, EndpointCableIn
    },
    // Ressoa Microfone (captura)
    {
        L"WaveMic", &WaveFilterCaptureCable, HOST_FORMATS(FormatsCable, ModesCable),
        L"TopologyMic", &TopoFilterCapture, RA_TOPO_CAPTURE_JACK, &JackMic,
        TRUE, EndpointCableOut
    }
};

const ULONG g_EndpointCount = SIZEOF_ARRAY(g_Endpoints);
