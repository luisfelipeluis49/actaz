//! Another case of the firm with the same CNJ number (#519). An appeal or an incident may share it, so the person
//! decides; the server only makes sure that they know.

use super::*;

/// Neutral on purpose: no title, client or responsible lawyer of a case that the person may not see.
const HIDDEN_CASE: &str =
    "Já existe um processo com este número ao qual você não tem acesso. Fale com um administrador do escritório.";
const KNOWN_CASE: &str = "Já existe um processo com este número neste escritório.";

#[laravel::input]
#[validate(authenticated)]
pub struct SameNumberInput {
    #[validate(max_length(30))]
    pub case_number: String,
    /// The case being edited.
    pub case_id: Option<i64>,
}

#[derive(Serialize)]
struct KnownCase {
    id: i64,
    title: String,
    status: String,
}

/// What the person may know about the other cases with this number.
#[derive(Serialize)]
struct SameNumber {
    cases: Vec<KnownCase>,
    /// Set when a case exists that the person may not see. Never for a sealed one: for them it does not exist.
    hidden: Option<&'static str>,
}

impl SameNumber {
    fn message(&self) -> Option<&'static str> {
        if self.cases.is_empty() {
            return self.hidden;
        }
        Some(KNOWN_CASE)
    }

    async fn find(user: &User, firm_id: i64, except: Option<i64>, number: &CnjNumber) -> laravel::Result<Self> {
        let same = LegalCase::firm_id.eq(firm_id)
            & LegalCase::cnj_condition(firm_id, number)?
            & LegalCase::id.ne(except.unwrap_or_default());
        let visible = LegalCase::query()
            .filter(same.clone() & LegalCase::disclosure_visibility(user.id, firm_id))
            .order_by(LegalCase::id.asc())
            .get()
            .await?;
        let open_to_others: Vec<i64> = LegalCase::query()
            .filter(same & LegalCase::is_sealed.eq(false))
            .get()
            .await?
            .into_iter()
            .map(|found| found.id)
            .collect();
        let hidden = open_to_others
            .iter()
            .any(|id| visible.iter().all(|seen| seen.id != *id));
        let cases = visible.into_iter().map(|found| KnownCase {
            id: found.id,
            title: found.text().title,
            status: found.status,
        });
        Ok(Self {
            cases: cases.collect(),
            hidden: hidden.then_some(HIDDEN_CASE),
        })
    }
}

/// Asked by the form when a number was typed. A POST, so the number stays out of addresses and server logs.
pub async fn same_number(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SameNumberInput>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;
    // The id of a case that the person may not see changes nothing. Otherwise trying ids would show which one it is.
    let edited = match input.case_id {
        Some(id) if LegalCase::can_view_id(user.id, ctx.firm.id, Some(id)).await? => Some(id),
        _ => None,
    };
    let found = match CnjNumber::parse(&input.case_number) {
        Ok(number) => SameNumber::find(&user, ctx.firm.id, edited, &number).await?,
        Err(_) => SameNumber {
            cases: Vec::new(),
            hidden: None,
        },
    };
    Ok(Json(json!(found)).with_header("cache-control", "private, no-store"))
}

/// The number of the form that nobody has confirmed yet.
pub(super) struct UnconfirmedNumber(Option<CnjNumber>);

impl UnconfirmedNumber {
    /// A sealed case keeps its own flow: the form tells the person about the other case, but saving asks nothing.
    pub(super) fn of(input: &CaseInput, sealed: bool) -> Self {
        let asks = !sealed && !input.confirm_same_number && input.case_type == CASE_TYPE_JUDICIAL;
        let typed = input.case_number.as_deref().filter(|_| asks);
        Self(typed.and_then(|number| CnjNumber::parse(number).ok()))
    }

    /// Refuses a number that another case has until the person confirms it. Saving a case without a change of its number
    /// asks nothing.
    pub(super) async fn check(&self, user: &User, firm_id: i64, current: Option<&LegalCase>) -> laravel::Result<()> {
        let Some(number) = &self.0 else {
            return Ok(());
        };
        if current.and_then(|c| c.text().case_number) == Some(number.to_string()) {
            return Ok(());
        }
        let found = SameNumber::find(user, firm_id, current.map(|c| c.id), number).await?;
        let Some(message) = found.message() else {
            return Ok(());
        };
        let mut errors = InvalidInput::new();
        errors.add("confirm_same_number", message);
        Err(errors.into())
    }
}
