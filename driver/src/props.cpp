/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    props.cpp

Abstract:

    Resposta padrão a KSPROPERTY_TYPE_BASICSUPPORT. Base: PropertyHandler_BasicSupport
    do kshelper.cpp do SimpleAudioSample.
--*/

#include "ressoa.h"

#pragma code_seg("PAGE")

NTSTATUS PropertyHandler_BasicSupport(_In_ PPCPROPERTY_REQUEST PropertyRequest, _In_ ULONG Flags)
{
    PAGED_CODE();

    if (PropertyRequest->ValueSize >= sizeof(KSPROPERTY_DESCRIPTION))
    {
        PKSPROPERTY_DESCRIPTION description = static_cast<PKSPROPERTY_DESCRIPTION>(PropertyRequest->Value);

        description->AccessFlags = Flags;
        description->DescriptionSize = sizeof(KSPROPERTY_DESCRIPTION);
        RtlZeroMemory(&description->PropTypeSet, sizeof(description->PropTypeSet));
        description->MembersListCount = 0;
        description->Reserved = 0;

        PropertyRequest->ValueSize = sizeof(KSPROPERTY_DESCRIPTION);
        return STATUS_SUCCESS;
    }

    if (PropertyRequest->ValueSize >= sizeof(ULONG))
    {
        *static_cast<PULONG>(PropertyRequest->Value) = Flags;
        PropertyRequest->ValueSize = sizeof(ULONG);
        return STATUS_SUCCESS;
    }

    PropertyRequest->ValueSize = 0;
    return STATUS_BUFFER_TOO_SMALL;
}
