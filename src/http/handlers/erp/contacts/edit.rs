//! "Novo cliente" and "Editar" for clients and leads (#519, ADR 0095).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, Props, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact::find_contact;
use crate::models::{Contact, ContactPolicy, PortalAccess, PortalAccessPolicy, User};
use crate::services::client_documents::{self, ClientDocument, Writer};
use crate::services::client_registration::{self, CheckedClient, TypedClient, create_client, update_client};
use crate::services::nfse::{ClientAddress, client_address};
use crate::services::portal;
use crate::support::municipalities::Municipality;

const PERSON: &str = "person";
const COMPANY: &str = "company";
const SAME_DOCUMENT: &str = "Já existe um contato com este CPF ou CNPJ neste escritório.";

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/clientes/novo", create);
    route.post("/erp/crm/clientes", store);
    route.get("/erp/crm/contacts/{id}/editar", edit);
    route.put("/erp/crm/contacts/{id}", update);
    route.post("/erp/crm/contatos/mesmo-documento", same_document);
}

#[laravel::input]
#[validate(authenticated)]
pub struct ClientInput {
    #[validate(required, one_of(["person", "company"]).message("Escolha pessoa física ou jurídica."))]
    pub kind: String,
    #[validate(required.message("Informe o nome."), max_length(255).message("Use até :max caracteres."))]
    pub name: String,
    #[validate(email.message("Informe um e-mail válido."), max_length(255).message("Use até :max caracteres."))]
    pub email: Option<String>,
    #[validate(max_length(50).message("Use até :max caracteres."))]
    pub phone: Option<String>,
    #[validate(max_length(255).message("Use até :max caracteres."))]
    pub contact_person: Option<String>,
    #[validate(max_length(30).message("Use até :max caracteres."))]
    pub document: Option<String>,
    pub address_postal_code: Option<String>,
    pub address_street: Option<String>,
    pub address_number: Option<String>,
    pub address_complement: Option<String>,
    pub address_district: Option<String>,
    pub address_city_ibge: Option<String>,
    /// The person saw that another contact has this document.
    #[serde(default)]
    pub confirm_same_document: bool,
    /// "Editar" only: the version of the contact that the form was opened with.
    pub revision: Option<String>,
    /// "Salvar e cadastrar outro".
    #[serde(default)]
    pub another: bool,
}

impl ClientInput {
    fn into_typed(self) -> TypedClient {
        TypedClient {
            is_company: self.kind == COMPANY,
            name: self.name,
            email: self.email,
            phone: self.phone,
            contact_person: self.contact_person,
            document: self.document,
            address: ClientAddress {
                street: self.address_street.unwrap_or_default(),
                number: self.address_number.unwrap_or_default(),
                complement: self.address_complement.unwrap_or_default(),
                district: self.address_district.unwrap_or_default(),
                city_ibge: self.address_city_ibge.unwrap_or_default(),
                state: String::new(),
                postal_code: self.address_postal_code.unwrap_or_default(),
            },
        }
    }
}

fn form_page(props: Props) -> Page {
    inertia::render("Erp/Crm/ClientForm", props)
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store")
}

async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    Ok(form_page(props! { firm => ctx.firm, client => Value::Null }))
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ClientInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    let another = input.another;
    let client = checked(ctx.firm.id, None, input).await?;
    let id = create_client(ctx.firm.id, &client, writer(&ctx, &user)).await?;
    let next = if another {
        "/erp/crm/clientes/novo".to_owned()
    } else {
        format!("/erp/crm/contacts/{id}")
    };
    Ok(Redirect::to(next).with("status", "Cliente cadastrado."))
}

fn writer(ctx: &FirmContext, user: &User) -> Writer {
    Writer {
        member_id: Some(ctx.membership.id),
        user_id: Some(user.id),
    }
}

/// The contact that the user may change; 404 for one that was anonymized.
async fn editable(user: &User, firm_id: i64, id: i64) -> laravel::Result<Contact> {
    let contact = find_contact(firm_id, id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;
    if contact.anonymized_at.is_some() {
        return Err(laravel::abort(404));
    }
    user.authorize(ContactPolicy::update, &contact).await?;
    Ok(contact)
}

async fn edit(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = editable(&user, ctx.firm.id, id).await?;
    let client = form_values(&contact).await?;
    Ok(form_page(props! { firm => ctx.firm, client => client }))
}

/// What the form shows. A stored document says the kind, also for a contact saved before the form asked for it.
async fn form_values(contact: &Contact) -> laravel::Result<Value> {
    // Read before the values: a change in between makes the form old, never the other way round.
    let revision = client_registration::revision(contact.firm_id, contact.id).await?;
    let contact = find_contact(contact.firm_id, contact.id).await?;
    let document = client_documents::find(contact.firm_id, contact.id).await?;
    let address = client_address(contact.firm_id, contact.id).await?;
    let is_company = document.as_ref().map_or(contact.is_company, ClientDocument::is_company);
    let city = address
        .as_ref()
        .and_then(|address| Municipality::find(&address.city_ibge));
    Ok(json!({
        "id": contact.id,
        "revision": revision,
        "contact_type": contact.contact_type,
        "kind": if is_company { COMPANY } else { PERSON },
        "name": contact.name,
        "email": contact.email,
        "phone": contact.phone,
        "contact_person": contact.contact_person,
        "document": document.map(|document| document.formatted()),
        "document_to_review": client_documents::number_to_review(contact.firm_id, contact.id).await?,
        "address": address,
        "city": city.map(|city| city.label()),
    }))
}

async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ClientInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = editable(&user, ctx.firm.id, id).await?;
    let revision = input.revision.clone();
    client_registration::ensure_current(ctx.firm.id, id, revision.as_deref()).await?;
    let client = checked(ctx.firm.id, Some(&contact), input).await?;
    ensure_may_change_login(&user, &contact, &client).await?;
    update_client((ctx.firm.id, id), revision.as_deref(), &client, writer(&ctx, &user)).await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{id}")).with("status", "Dados salvos."))
}

async fn checked(firm_id: i64, contact: Option<&Contact>, input: ClientInput) -> laravel::Result<CheckedClient> {
    let stored = match contact {
        Some(contact) => client_documents::find(firm_id, contact.id).await?,
        None => None,
    };
    let confirmed = input.confirm_same_document;
    let mut errors = InvalidInput::new();
    let client = input.into_typed().check(stored.as_ref(), &mut errors);
    let new_document = client.document.as_ref().filter(|typed| stored.as_ref() != Some(*typed));
    if let Some(document) = new_document.filter(|_| !confirmed) {
        let others = client_documents::others_with(firm_id, document, contact.map(|contact| contact.id)).await?;
        if !others.is_empty() {
            errors.add("confirm_same_document", SAME_DOCUMENT);
        }
    }
    if errors.is_empty() {
        Ok(client)
    } else {
        Err(errors.into())
    }
}

/// The client portal sends its login to this e-mail, so changing it gives somebody else the access to the portal.
async fn ensure_may_change_login(user: &User, contact: &Contact, client: &CheckedClient) -> laravel::Result<()> {
    let Some(email) = client.new_email(contact) else {
        return Ok(());
    };
    let access = PortalAccess::find_for_contact(contact.firm_id, contact.id).await?;
    let in_use = access.is_some_and(|access| access.status != "revogado");
    if in_use && !PortalAccessPolicy::manage(user, contact.firm_id).await {
        let message = "Este e-mail é o acesso do cliente ao portal. Peça a troca a quem administra o portal.";
        return Err(InvalidInput::new().with("email", message).into());
    }
    let taken = match email {
        Some(email) if in_use => portal::email_opens_another_access(contact.firm_id, contact.id, email).await?,
        _ => false,
    };
    if taken {
        let message =
            "Este e-mail já é o acesso de outro contato ao portal. Use outro e-mail, ou revogue um dos acessos.";
        return Err(InvalidInput::new().with("email", message).into());
    }
    Ok(())
}

#[laravel::input]
#[validate(authenticated)]
pub struct SameDocumentInput {
    #[validate(max_length(30))]
    pub document: String,
    /// The contact being edited.
    pub contact_id: Option<i64>,
}

/// Asked by the form when a document was typed. A POST, so the number stays out of addresses and server logs.
async fn same_document(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SameDocumentInput>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::view_any, ctx.firm.id).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    let contacts = match ClientDocument::parse(&input.document) {
        Some(document) => client_documents::others_with(ctx.firm.id, &document, input.contact_id).await?,
        None => Vec::new(),
    };
    Ok(Json(json!({ "contacts": contacts })).with_header("cache-control", "private, no-store"))
}

/// Document and address on the page of the contact: whole for those who may edit, the last four digits for the others.
pub(super) async fn identity_props(user: &User, contact: &Contact) -> laravel::Result<Props> {
    let document = client_documents::find(contact.firm_id, contact.id).await?;
    let to_review = client_documents::number_to_review(contact.firm_id, contact.id).await?;
    let can_edit = ContactPolicy::update(user, contact).await;
    let (shown, address) = if can_edit {
        let address = client_address(contact.firm_id, contact.id).await?;
        (
            document.map(|document| document.formatted()),
            address.map(|address| address.postal_line()),
        )
    } else {
        (document.map(|document| document.masked()), None)
    };
    Ok(props! {
        can_edit => can_edit,
        document => shown,
        document_to_review => to_review,
        address => address,
    })
}
