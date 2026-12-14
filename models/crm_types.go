package models

// PracticeArea is the legal field of an opportunity. The values mirror the
// opportunities_practice_area_check constraint and the fee rules in
// support/fees, which treat some areas differently.
type PracticeArea string

// The nine practice areas allowed by the database CHECK.
const (
	AreaCivel          PracticeArea = "civel"
	AreaTrabalhista    PracticeArea = "trabalhista"
	AreaPrevidenciario PracticeArea = "previdenciario"
	AreaCriminal       PracticeArea = "criminal"
	AreaFamilia        PracticeArea = "familia"
	AreaTributario     PracticeArea = "tributario"
	AreaEmpresarial    PracticeArea = "empresarial"
	AreaConsumidor     PracticeArea = "consumidor"
	AreaOutro          PracticeArea = "outro"
)

// ContactType says whether a contact is still a lead or already a client.
// contacts.contact_type has no CHECK; the application keeps these two values.
type ContactType string

// The two contact types.
const (
	ContactLead   ContactType = "lead"
	ContactClient ContactType = "client"
)

// ContactStatus is the lifecycle of a contact (set by the application, no
// database CHECK).
type ContactStatus string

// The contact statuses.
const (
	ContactNew       ContactStatus = "new"
	ContactActive    ContactStatus = "active"
	ContactConverted ContactStatus = "converted"
	ContactArchived  ContactStatus = "archived"
	ContactDiscarded ContactStatus = "discarded"
	ContactMerged    ContactStatus = "merged"
)

// ContactSource is the channel a contact came from (no database CHECK); it
// matches the capture channels of services/crmcapture.
type ContactSource string

// The contact sources.
const (
	SourceManual         ContactSource = "manual"
	SourceWebsiteForm    ContactSource = "website_form"
	SourceWebsiteChatbot ContactSource = "website_chatbot"
	SourceWhatsapp       ContactSource = "whatsapp"
	SourceClientPortal   ContactSource = "client_portal"
)

// StageKind is funnel_stages_kind_check: open, won or lost.
type StageKind string

// The three stage kinds.
const (
	StageOpen StageKind = "open"
	StageWon  StageKind = "won"
	StageLost StageKind = "lost"
)

// OpportunityStatus is opportunities_status_check; it follows the kind of the
// stage the opportunity sits in.
type OpportunityStatus string

// The three opportunity statuses.
const (
	OpportunityOpen OpportunityStatus = "open"
	OpportunityWon  OpportunityStatus = "won"
	OpportunityLost OpportunityStatus = "lost"
)

// FollowUpStatus is follow_ups_status_check.
type FollowUpStatus string

// The four follow-up statuses.
const (
	FollowUpPending   FollowUpStatus = "pending"
	FollowUpDue       FollowUpStatus = "due"
	FollowUpDone      FollowUpStatus = "done"
	FollowUpCancelled FollowUpStatus = "cancelled"
)

// PracticeAreas lists the nine areas allowed by opportunities_practice_area_check.
var PracticeAreas = []string{
	string(AreaCivel), string(AreaTrabalhista), string(AreaPrevidenciario),
	string(AreaCriminal), string(AreaFamilia), string(AreaTributario),
	string(AreaEmpresarial), string(AreaConsumidor), string(AreaOutro),
}

// LossReasons lists the seven predefined loss categories (LGPD art. 6 I, III).
var LossReasons = []string{
	"preco", "concorrencia", "fora_do_escopo", "conflito_interesses",
	"sem_retorno", "desistencia", "outro",
}

// ConsentPurposes lists the three LGPD consent purposes tracked on contacts.
var ConsentPurposes = []string{
	"service_sensitive_data", "newsletter", "whatsapp_messaging",
}

// InteractionKinds lists the seven interaction types allowed by contact_interactions_kind_check.
var InteractionKinds = []string{
	"ligacao", "email", "reuniao", "whatsapp", "nota", "agendamento", "documentos",
}

// InteractionDirections lists the three interaction directions.
var InteractionDirections = []string{"entrada", "saida", "interna"}

// ChecklistItemKinds lists the two intake checklist item kinds.
var ChecklistItemKinds = []string{"documento", "tarefa"}

// ChecklistItemStatuses lists the three intake checklist item statuses.
var ChecklistItemStatuses = []string{"pendente", "recebido", "dispensado"}
