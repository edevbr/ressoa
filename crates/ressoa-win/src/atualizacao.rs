//! Manifesto de atualização: baixa, confere a assinatura com as chaves embutidas e decide (a lógica pura fica em
//! `ressoa_config::atualizacao`; rede e criptografia em `atualizacao_net`). Usado pelo supervisor e pela interface.

use crate::atualizacao_net;
use ressoa_config::atualizacao::{self as at, Dados, Decisao, Envelope};

/// O manifesto real tem menos de 2 KB.
const LIMITE_MANIFESTO: usize = 64 * 1024;

/// URL do manifesto. Em build de depuração, `RESSOA_MANIFESTO` aponta para outro (testes locais).
pub fn url_manifesto() -> String {
    #[cfg(debug_assertions)]
    if let Some(url) = std::env::var("RESSOA_MANIFESTO")
        .ok()
        .filter(|u| !u.is_empty())
    {
        return url;
    }
    at::URL_MANIFESTO.to_string()
}

/// Baixa o manifesto, confere a assinatura e decide para a versão `instalada`.
pub fn buscar(instalada: &str) -> Result<Decisao, String> {
    let texto = atualizacao_net::baixar_texto(&url_manifesto(), LIMITE_MANIFESTO)?;
    let dados = validar(&texto, at::CHAVES_PUBLICAS)?;
    decidir(instalada, dados)
}

/// Confere a assinatura do envelope com alguma das `chaves` e devolve os dados assinados.
pub fn validar(texto: &str, chaves: &[[u8; 64]]) -> Result<Dados, String> {
    let envelope: Envelope =
        serde_json::from_str(texto).map_err(|e| format!("manifesto inválido: {e}"))?;
    let assinatura = at::base64_decodificar(&envelope.assinatura)
        .ok_or("assinatura do manifesto em formato inválido")?;
    let mensagem = envelope.dados.as_bytes();
    if !chaves
        .iter()
        .any(|k| atualizacao_net::verificar_assinatura(k, mensagem, &assinatura))
    {
        return Err("o manifesto não tem uma assinatura válida".into());
    }
    serde_json::from_str(&envelope.dados).map_err(|e| format!("dados do manifesto inválidos: {e}"))
}

#[cfg(not(debug_assertions))]
fn decidir(instalada: &str, dados: Dados) -> Result<Decisao, String> {
    at::decidir(instalada, dados)
}

/// Em depuração, `RESSOA_PREFIXO_TESTE` (ex.: `http://127.0.0.1:8765/`) vale como origem permitida do instalador, para
/// testar a atualização de ponta a ponta sem publicar nada.
#[cfg(debug_assertions)]
fn decidir(instalada: &str, mut dados: Dados) -> Result<Decisao, String> {
    let teste = std::env::var("RESSOA_PREFIXO_TESTE")
        .ok()
        .filter(|p| !p.is_empty());
    let Some(resto) = teste.and_then(|p| {
        dados
            .url
            .strip_prefix(&p)
            .map(|r| (p.clone(), r.to_string()))
    }) else {
        return at::decidir(instalada, dados);
    };
    let original = std::mem::replace(
        &mut dados.url,
        format!("{}{}", at::PREFIXO_DOWNLOAD, resto.1),
    );
    let devolver = |mut d: Dados| {
        d.url = original.clone();
        d
    };
    Ok(match at::decidir(instalada, dados)? {
        Decisao::Nada => Decisao::Nada,
        Decisao::Normal(d) => Decisao::Normal(devolver(d)),
        Decisao::Obrigatoria(d) => Decisao::Obrigatoria(devolver(d)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chave e assinatura reais (PowerShell `ECDsaCng.SignData`) da mensagem `{"versao":"teste"}`.
    const ASSINATURA_REAL: &str =
        "6v6rZfrWFQHbB8OVpxGDEF7Jc3kwkVzfwYbRaZ9cBGFOc4L548KQ3V2kQ2ZXvSCIWy34ak2xl95+banuVu7vpg==";

    fn envelope(dados: &str, assinatura: &str) -> String {
        serde_json::to_string(&Envelope {
            dados: dados.into(),
            assinatura: assinatura.into(),
        })
        .unwrap()
    }

    #[test]
    fn assinatura_real_passa_e_dados_incompletos_sao_recusados() {
        let erro = validar(
            &envelope(r#"{"versao":"teste"}"#, ASSINATURA_REAL),
            at::CHAVES_PUBLICAS,
        )
        .unwrap_err();
        assert!(erro.contains("dados do manifesto"), "{erro}");
    }

    #[test]
    fn dados_alterados_sao_recusados_pela_assinatura() {
        let erro = validar(
            &envelope(r#"{"versao":"teste2"}"#, ASSINATURA_REAL),
            at::CHAVES_PUBLICAS,
        )
        .unwrap_err();
        assert!(erro.contains("assinatura válida"), "{erro}");
    }

    #[test]
    fn sem_chave_nenhuma_nada_passa() {
        assert!(validar(&envelope(r#"{"versao":"teste"}"#, ASSINATURA_REAL), &[]).is_err());
    }

    #[test]
    fn lixo_e_recusado() {
        assert!(validar("não é json", at::CHAVES_PUBLICAS).is_err());
        assert!(validar(&envelope("{}", "@@@"), at::CHAVES_PUBLICAS).is_err());
    }
}
