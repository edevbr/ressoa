# Avisos de terceiros

O driver `RessoaAudio` (pasta `driver/`) é derivado do exemplo **SimpleAudioSample** do repositório
[microsoft/Windows-driver-samples](https://github.com/microsoft/Windows-driver-samples)
(`audio/simpleaudiosample`, commit `bc620750290b6bd463a8168ade5e54255ab9cac7`; a tabela de endpoints segue o padrão do
`audio/sysvad`, do mesmo repositório), licenciado sob a **Microsoft Public License (MS-PL)**:

    Copyright (c) Microsoft Corporation All Rights Reserved

Arquivos com partes derivadas: `src/adapter.cpp`, `src/endpoints.cpp`, `src/newdelete.cpp`, `src/props.cpp`,
`src/ressoa.h`, `src/stream.cpp`, `src/topology.cpp`, `src/wave.cpp`, `RessoaAudio.inx` e `RessoaAudio.rc`.
Cada um deles mantém o aviso de copyright da Microsoft no cabeçalho. `src/cable.cpp`/`src/cable.h` e o resto
(`scripts/gerar-driver.ps1`, `Directory.Build.props`, `RessoaAudio.vcxproj`) são do Ressoa.

O que o Ressoa mudou: sem KMDF, sem microfone-array, sem gerador de tom, sem gravação em arquivo, sem DRM, sem nós de
volume/mudo/medidor, sem gerenciamento de energia próprio; endpoints e formatos novos; cabo (buffer circular) entre a saída
e a captura do microfone; stream com relógio por QPC.

## Texto da licença (MS-PL)

    The Microsoft Public License (MS-PL)
    Copyright (c) 2015 Microsoft
    
    This license governs use of the accompanying software. If you use the software, you
     accept this license. If you do not accept the license, do not use the software.
    
    1. Definitions
     The terms "reproduce," "reproduction," "derivative works," and "distribution" have the
     same meaning here as under U.S. copyright law.
     A "contribution" is the original software, or any additions or changes to the software.
     A "contributor" is any person that distributes its contribution under this license.
     "Licensed patents" are a contributor's patent claims that read directly on its contribution.
    
    2. Grant of Rights
     (A) Copyright Grant- Subject to the terms of this license, including the license conditions and limitations in section 3, each contributor grants you a non-exclusive, worldwide, royalty-free copyright license to reproduce its contribution, prepare derivative works of its contribution, and distribute its contribution or any derivative works that you create.
     (B) Patent Grant- Subject to the terms of this license, including the license conditions and limitations in section 3, each contributor grants you a non-exclusive, worldwide, royalty-free license under its licensed patents to make, have made, use, sell, offer for sale, import, and/or otherwise dispose of its contribution in the software or derivative works of the contribution in the software.
    
    3. Conditions and Limitations
     (A) No Trademark License- This license does not grant you rights to use any contributors' name, logo, or trademarks.
     (B) If you bring a patent claim against any contributor over patents that you claim are infringed by the software, your patent license from such contributor to the software ends automatically.
     (C) If you distribute any portion of the software, you must retain all copyright, patent, trademark, and attribution notices that are present in the software.
     (D) If you distribute any portion of the software in source code form, you may do so only under this license by including a complete copy of this license with your distribution. If you distribute any portion of the software in compiled or object code form, you may only do so under a license that complies with this license.
     (E) The software is licensed "as-is." You bear the risk of using it. The contributors give no express warranties, guarantees or conditions. You may have additional consumer rights under your local laws which this license cannot change. To the extent permitted under your local laws, the contributors exclude the implied warranties of merchantability, fitness for a particular purpose and non-infringement.

## Kit de driver (não incluído no repositório)

O `scripts/gerar-driver.ps1` baixa, para fora do repositório, os pacotes NuGet `Microsoft.Windows.WDK.x64`,
`Microsoft.Windows.SDK.CPP` e `Microsoft.Windows.SDK.CPP.x64` (licença da Microsoft: `LICENSE.txt` dentro de cada pacote;
o WDK exige aceitar o contrato de licença) e o VSIX "Windows Driver Kit" do Visual Studio. Nada disso é redistribuído aqui.
