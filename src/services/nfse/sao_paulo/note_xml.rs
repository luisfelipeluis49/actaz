//! A note cut out of the city's reply so that it still means the same alone.

use roxmltree::Node;

use crate::services::nfse::xml::escape_xml;

/// The bytes of `node` in `source`. A namespace that the note inherits from the reply is declared on its own start
/// tag; without one the bytes stay as the city sent them.
pub(super) fn standalone_xml(node: Node<'_, '_>, source: &str) -> Option<String> {
    let xml = source.get(node.range())?;
    let name_end = xml.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))?;
    let (name, rest) = xml.split_at(name_end);
    let own = attribute_names(rest);
    let inherited: String = node
        .namespaces()
        .filter(|space| space.name() != Some("xml"))
        .map(|space| {
            let attribute = space
                .name()
                .map_or("xmlns".to_owned(), |prefix| format!("xmlns:{prefix}"));
            (attribute, space.uri())
        })
        .filter(|(attribute, _)| !own.contains(&attribute.as_str()))
        .map(|(attribute, uri)| format!(" {attribute}=\"{}\"", escape_xml(uri)))
        .collect();
    Some(format!("{name}{inherited}{rest}"))
}

/// Names of the attributes in a start tag, read from the end of the element's name. The text was parsed before, so
/// every value is quoted.
fn attribute_names(start_tag: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = start_tag;
    while let Some((before, after)) = rest.split_once('=') {
        if before.contains('>') {
            break;
        }
        names.push(before.trim());
        let Some((quote, value)) = after.trim_start().split_at_checked(1) else {
            break;
        };
        let Some((_, next)) = value.split_once(quote) else {
            break;
        };
        rest = next;
    }
    names
}
