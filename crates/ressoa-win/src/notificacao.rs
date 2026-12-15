//! Notificação do Windows (toast) para um app sem pacote. O Windows só mostra o toast de um AppUserModelID que
//! tem atalho no menu Iniciar com o mesmo ID: o `ressoa install` grava `AUMID` no atalho "Ressoa", e o nome do
//! atalho é o que aparece como origem da notificação.
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

/// AppUserModelID do Ressoa (atalho "Ressoa" do menu Iniciar e origem das notificações).
pub const AUMID: &str = "Evandro.Ressoa";

/// Mostra uma notificação do Windows com título e texto. Entra no apartamento multithread da thread se ela ainda
/// não tem um (as classes do WinRT precisam de um).
pub fn mostrar(titulo: &str, texto: &str) -> Result<(), String> {
    let _ = crate::com::init_mta();
    mostrar_xml(&xml_toast(titulo, texto))
        .map_err(|e| format!("Não foi possível mostrar a notificação do Windows: {e}"))
}

fn mostrar_xml(xml: &str) -> windows::core::Result<()> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
}

fn xml_toast(titulo: &str, texto: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escapar(titulo),
        escapar(texto)
    )
}

/// Os cinco caracteres que o XML não aceita soltos no texto (as notas da versão vêm do manifesto).
fn escapar(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_cannot_break_out_of_the_toast_xml() {
        assert_eq!(
            xml_toast("A & B", "<text>\"x\" 'y'</text>"),
            "<toast><visual><binding template=\"ToastGeneric\"><text>A &amp; B</text>\
             <text>&lt;text&gt;&quot;x&quot; &apos;y&apos;&lt;/text&gt;</text></binding></visual></toast>"
        );
    }

    #[test]
    fn the_escaped_xml_is_accepted_by_windows() {
        crate::com::init_mta().unwrap();
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(xml_toast(
            "Ressoa & Cia",
            "<b>\"nova\" 'versão'</b>",
        )))
        .unwrap();
    }
}
