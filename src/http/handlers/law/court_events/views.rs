use super::*;

// --- Views -----------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct HearingView {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub case_number: Option<String>,
    pub hearing_type: String,
    pub mode: String,
    pub status: String,
    /// Local (São Paulo) day and times.
    pub date: civil::Date,
    pub start_time: String,
    pub end_time: Option<String>,
    /// Local `YYYY-MM-DDTHH:MM`, ready for a `datetime-local` input.
    pub starts_local: String,
    pub ends_local: Option<String>,
    pub location: Option<String>,
    pub link: Option<String>,
    pub outcome_notes: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

#[derive(Serialize)]
pub struct ExaminationView {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_title: Option<String>,
    pub case_number: Option<String>,
    pub expert_name: String,
    pub specialty: Option<String>,
    pub appointment_order_date: Option<civil::Date>,
    pub examination_date: Option<civil::Date>,
    pub examination_time: Option<String>,
    pub examination_local: Option<String>,
    pub examination_place: Option<String>,
    pub report_due_on: Option<civil::Date>,
    pub assistant_expert_name: Option<String>,
    pub fee_cents: Option<i64>,
    pub currency: String,
    pub status: String,
    pub notes: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub responsible_name: Option<String>,
}

#[derive(Serialize)]
pub struct MemberOption {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct CaseOption {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
}

#[derive(Serialize)]
pub struct DerivedRuleOption {
    pub code: &'static str,
    pub title: &'static str,
    pub legal_basis: &'static str,
    pub trigger_event: &'static str,
    pub length: u32,
}

/// Names used to label rows: case titles and numbers, and member names.
pub struct Labels {
    pub cases: HashMap<i64, (String, Option<String>)>,
    pub members: HashMap<i64, String>,
}

impl Labels {
    fn case(&self, id: i64) -> (Option<String>, Option<String>) {
        self.cases
            .get(&id)
            .map(|(title, number)| (Some(title.clone()), number.clone()))
            .unwrap_or((None, None))
    }

    fn member(&self, id: Option<i64>) -> Option<String> {
        id.and_then(|id| self.members.get(&id).cloned())
    }
}

pub fn hearing_view(hearing: Hearing, labels: &Labels) -> laravel::Result<HearingView> {
    let starts = hearing.starts_at.in_tz(TIMEZONE)?;
    let ends = hearing.ends_at.map(|t| t.in_tz(TIMEZONE)).transpose()?;
    let (case_title, case_number) = labels.case(hearing.legal_case_id);

    Ok(HearingView {
        date: starts.date(),
        start_time: starts.strftime("%H:%M").to_string(),
        end_time: ends.as_ref().map(|e| e.strftime("%H:%M").to_string()),
        starts_local: starts.strftime(LOCAL_DATETIME).to_string(),
        ends_local: ends.as_ref().map(|e| e.strftime(LOCAL_DATETIME).to_string()),
        responsible_name: labels.member(hearing.responsible_user_id),
        case_title,
        case_number,
        id: hearing.id,
        legal_case_id: hearing.legal_case_id,
        hearing_type: hearing.hearing_type,
        mode: hearing.mode,
        status: hearing.status,
        location: hearing.location,
        link: hearing.link,
        outcome_notes: hearing.outcome_notes,
        responsible_user_id: hearing.responsible_user_id,
    })
}

pub fn examination_view(examination: ExpertExamination, labels: &Labels) -> laravel::Result<ExaminationView> {
    let at = examination.examination_at.map(|t| t.in_tz(TIMEZONE)).transpose()?;
    let (case_title, case_number) = labels.case(examination.legal_case_id);

    Ok(ExaminationView {
        examination_date: at.as_ref().map(|z| z.date()),
        examination_time: at.as_ref().map(|z| z.strftime("%H:%M").to_string()),
        examination_local: at.as_ref().map(|z| z.strftime(LOCAL_DATETIME).to_string()),
        responsible_name: labels.member(examination.responsible_user_id),
        case_title,
        case_number,
        id: examination.id,
        legal_case_id: examination.legal_case_id,
        expert_name: examination.expert_name,
        specialty: examination.specialty,
        appointment_order_date: examination.appointment_order_date,
        examination_place: examination.examination_place,
        report_due_on: examination.report_due_on,
        assistant_expert_name: examination.assistant_expert_name,
        fee_cents: examination.fee_cents,
        currency: examination.currency,
        status: examination.status,
        notes: examination.notes,
        responsible_user_id: examination.responsible_user_id,
    })
}

pub fn derived_rule_options() -> Vec<DerivedRuleOption> {
    DerivedDeadlineRule::ALL
        .into_iter()
        .map(|rule| DerivedRuleOption {
            code: rule.code(),
            title: rule.title(),
            legal_basis: rule.legal_basis(),
            trigger_event: rule.trigger_event(),
            length: rule.length(),
        })
        .collect()
}
