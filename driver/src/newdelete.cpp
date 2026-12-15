/*++

Copyright (c) Microsoft Corporation All Rights Reserved (partes derivadas do exemplo SimpleAudioSample, MS-PL;
ver driver\THIRD_PARTY_NOTICES.md). Alterações de Evandro, 2026.

Module Name:

    newdelete.cpp

Abstract:

    Operadores new/delete sobre o pool NX (ExAllocatePool2). Os objetos dos
    miniports e streams são sempre alocados no pool não paginável. O destrutor virtual
    dos objetos (CUnknown::Release) chama o delete com tamanho.
--*/

#include "ressoa.h"

#pragma code_seg()

PVOID operator new(size_t size, ULONG tag)
{
    return ExAllocatePool2(POOL_FLAG_NON_PAGED, size, tag);
}

void __cdecl operator delete(PVOID p, size_t size)
{
    UNREFERENCED_PARAMETER(size);

    if (p)
    {
        ExFreePoolWithTag(p, RESSOA_POOLTAG);
    }
}
