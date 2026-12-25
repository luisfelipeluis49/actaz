pub mod activity_log;
pub mod agent_runtime;
pub mod appointment;
pub mod caderno_run;
pub mod calendar_entry;
pub mod case_act_explanation;
pub mod case_court;
pub mod case_expense;
pub mod case_fee;
pub mod case_member;
pub mod channel_capture;
pub mod confidentiality;
pub mod connector;
pub mod contact;
pub mod contact_consent;
pub mod contact_interaction;
pub mod court;
pub mod court_credential;
pub mod data_subject_request;
pub mod deadline;
pub mod deadline_acts;
pub mod deadline_change;
pub mod deadline_kind_check;
pub mod deadline_moves;
pub mod deadline_portal;
pub mod deadline_review;
// Deadline work workflow and filing proofs (#29)
pub mod deadline_workflow;
pub mod djen_tribunal;
pub mod document_requirement;
pub mod expert_examination;
pub mod federal_norm;
pub mod filing_credential;
pub mod filing_member_cpf;
pub mod filing_package;
pub mod filing_proof;
pub mod finance;
pub mod finance_budget;
pub mod finance_collection;
pub mod firm;
pub mod firm_context;
pub mod firm_memory;
pub mod firm_site_content;
pub mod firm_site_theme;
// Follow-ups (#36)
pub mod follow_up;
pub mod funnel_stage;
pub mod hearing;
pub mod intake_checklist;
pub mod intake_checklist_template;
pub mod legal_authority;
pub mod legal_case;
pub mod marketing_inquiry;
pub mod member_oab_registration;
pub mod notification;
pub mod opportunity;
pub mod outbound_webhook;
pub mod payment;
pub mod personal_access_token;
pub mod place_names;
pub mod portal;
pub mod process_monitor;
pub mod profile;
pub mod proposal;
pub mod proposal_template;
pub mod publication;
pub mod publication_watchlist;
pub mod rag_chunk;
pub mod report;
pub mod scheduled_report;
pub mod seccional_fee_minimum;
pub mod signature;
pub mod tax;
// Stagnation alerts (#31)
pub mod document_obligation;
pub mod document_template;
pub mod publication_review;
pub mod sealed_case_view;
pub mod security_governance;
pub mod stagnation_alert;
pub mod stagnation_rule;
pub mod task;
pub mod user;
pub mod user_lifecycle;
pub mod vault_document;
pub mod whatsapp;

pub use activity_log::{ActivityLog, record_activity};
pub use agent_runtime::{
    AUDIT_AGENTS_PERMISSION, AgentMessageRecord, AgentPlanRevision, AgentProposal, AgentProposalPolicy, AgentRun,
    AgentRunAttachment, AgentSession, AgentSessionPolicy, AgentSubtask, AgentToolCall, AgentToolCallCase,
    AgentToolCallSource, AiUsageEvent, USE_AGENTS_PERMISSION,
};
pub use appointment::{Appointment, AppointmentFactory, AppointmentPolicy};
pub use caderno_run::{CadernoRun, CadernoRunPolicy};
pub use calendar_entry::{CalendarEntry, CalendarEntryFactory, CalendarEntryPolicy};
pub use case_act_explanation::{CaseActExplanation, CaseActExplanationPolicy};
pub use case_expense::{CaseExpense, CaseExpensePolicy, CaseExpenseReceipt, CaseExpenseReceiptPolicy};
pub use case_fee::{
    CaseFeeAgreement, CaseFeeAgreementPolicy, CaseFeeEvent, CaseFeeEventPolicy, SucumbenciaSplitAgreement,
    SucumbenciaSplitAgreementPolicy,
};
pub use case_member::{CaseMember, CaseMemberPolicy};
pub use channel_capture::{ChannelCaptureEntry, ChannelCaptureEntryPolicy};
pub use confidentiality::{
    BreakGlassRequest, BreakGlassRequestPolicy, CONFIDENTIAL_VIEW_ALL_PERMISSION, ConfidentialAccessLog,
    ConfidentialAccessLogPolicy, EXPORT_DATA_PERMISSION, InAppNotification, InAppNotificationPolicy,
    LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LEVEL_SIGILOSO,
};
pub use connector::{
    ConnectorAuditLog, ConnectorConnection, ConnectorOAuthState, ConnectorPolicy, PROVIDER_MICROSOFT_365,
    STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED, USE_CONNECTORS_PERMISSION,
};
pub use contact::{Contact, ContactFactory, ContactPolicy};
pub use court::{Court, CourtCalendarYear, CourtPolicy, CourtUnit};
pub use court_credential::{CourtCredential, CourtCredentialPolicy};
pub use data_subject_request::{
    DataSubjectRequest, DataSubjectRequestEvent, DataSubjectRequestPolicy, LGPD_MANAGE_PERMISSION,
};
pub use deadline::{Deadline, DeadlineFactory, DeadlinePolicy};
pub use deadline_change::{DeadlineChange, DeadlineChangeKind};
pub use deadline_review::{DeadlineReview, DeadlineReviewPolicy};
pub use djen_tribunal::{DjenTribunal, DjenTribunalPolicy};
pub use document_requirement::{
    DETECTED_KINDS, DocumentRequirement, DocumentRequirementPolicy, DocumentValidationResult, EXPECTED_KINDS,
    REQUIREMENT_STATUSES, VALIDATE_DOCUMENTS_PERMISSION, expected_kind_label_pt,
};
pub use expert_examination::{ExpertExamination, ExpertExaminationFactory, ExpertExaminationPolicy};
pub use federal_norm::{
    FederalNorm, FederalNormArticle, FederalNormPolicy, FederalNormRevision, NORM_CHANGE_KINDS, NORM_TYPES,
    NORM_VALIDITY_STATUSES, norm_change_kind_label_pt, norm_type_label_pt, norm_validity_label_pt,
    norm_validity_warning_pt,
};
pub use filing_credential::{CertificateUsageLog, FilingCredential, FilingCredentialPolicy};
pub use filing_member_cpf::FilingMemberCpf;
pub use filing_package::{
    FilingAttempt, FilingPackage, FilingPackageAttachment, FilingPackagePolicy, ResolvedPackageMetadata,
    SealedFilingPackageMetadata,
};
pub use filing_proof::{FilingProof, FilingProofPolicy};
pub use finance::{
    BankStatementImport, BankStatementLine, ClientFundReceipt, ClientFundStatement, FeeRetentionAuthorization,
    FinancePolicy,
};
pub use finance_budget::{FinanceBudget, FinanceBudgetLine, FinanceBudgetLinePolicy, FinanceBudgetPolicy};
pub use finance_collection::{CollectionOutbox, CollectionReminder, EconomicIndex, FinanceTitleCharge};
pub use firm::{FaqItem, Firm, FirmFactory, FirmPolicy};
pub use firm_memory::{FirmMemory, FirmMemoryPolicy};
pub use firm_site_content::{DemoWebsite, PublicSiteContent, PublishedLawyer};
pub use firm_site_theme::{FirmSiteTheme, FirmSiteThemeFactory, FirmSiteThemePolicy};
pub use follow_up::{FollowUp, FollowUpPolicy};
pub use hearing::{Hearing, HearingFactory, HearingPolicy};
pub use legal_authority::{
    CHANGE_KINDS, COURTS, KINDS, LegalAuthority, LegalAuthorityPolicy, LegalAuthorityRevision, VALIDITY_STATUSES,
    change_kind_label_pt, kind_label_pt, validity_status_label_pt, validity_warning_pt,
};
pub use legal_case::{LegalCase, LegalCaseFactory, LegalCasePolicy, VIEW_CASES_PERMISSION};
pub use marketing_inquiry::MarketingInquiry;
pub use member_oab_registration::{MemberOabRegistration, MemberOabRegistrationFactory, MemberOabRegistrationPolicy};
pub use notification::{MailOutbox, MailOutboxPolicy, NotificationPreference, NotificationPreferencePolicy};
pub use outbound_webhook::{
    DELIVERY_STATUS_DELIVERED, DELIVERY_STATUS_FAILED, DELIVERY_STATUS_PENDING, OutboundWebhook,
    OutboundWebhookDelivery, OutboundWebhookPolicy,
};
pub use payment::{
    FinanceCharge, FinanceChargePolicy, PaymentProviderConnection, PaymentProviderConnectionPolicy,
    PaymentWebhookInbox, PaymentWebhookInboxPolicy,
};
pub use personal_access_token::{PersonalAccessToken, PersonalAccessTokenPolicy};
pub use portal::{
    MANAGE_PORTAL_PERMISSION, PORTAL_ACCESS_STATUSES, PortalAccess, PortalAccessPolicy, PortalAuditLog,
    PortalLoginToken, PortalSession,
};
pub use profile::{FirmUser, FirmUserPolicy, Permission, Profile, ProfileFactory, ProfilePermission};
pub use publication::{
    Publication, PublicationDeadline, PublicationFactory, PublicationImportRun, PublicationPolicy, PublicationRevision,
};
pub use security_governance::{
    ExportLog, FirmSecurityPolicy, FirmSecurityPolicyPolicy, LgpdGovernanceRecord, LgpdGovernanceRecordPolicy,
    LoginAttempt, SecurityIncident, SecurityIncidentEvent, SecurityIncidentPolicy, UserTwoFactor,
};
// Stagnation alerts (#31)
pub use document_obligation::{DocumentObligation, DocumentObligationPolicy};
pub use document_template::{
    CLAUSE_CATEGORIES, DocumentClause, DocumentClauseVersion, DocumentGeneration, DocumentTemplate,
    DocumentTemplatePolicy, DocumentTemplateVersion, MANAGE_TEMPLATES_PERMISSION, USE_TEMPLATES_PERMISSION,
};
pub use process_monitor::{ProcessMonitor, ProcessMonitorPolicy, ProcessMovement};
pub use publication_review::{PublicationReview, PublicationReviewPolicy};
pub use publication_watchlist::{PublicationWatchlist, PublicationWatchlistHit, PublicationWatchlistPolicy};
pub use rag_chunk::RagChunk;
pub use scheduled_report::{ScheduledReport, ScheduledReportPolicy, ScheduledReportRecipient, ScheduledReportRun};
pub use sealed_case_view::{SealedCaseView, SealedCaseViewPolicy};
pub use signature::{SignatureRequest, SignatureRequestPolicy};
pub use stagnation_alert::{StagnationAlert, StagnationAlertFactory, StagnationAlertPolicy};
pub use stagnation_rule::{StagnationRule, StagnationRuleFactory, StagnationRulePolicy};
pub use task::{Task, TaskFactory, TaskPolicy};
pub use tax::TaxPolicy;
pub use user::{User, UserFactory};
pub use user_lifecycle::{AccessReview, SodOverride};
pub use vault_document::{
    DISPOSE_PERMISSION, LIFECYCLE_STATES, MANAGE_LIFECYCLE_PERMISSION, ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL,
    STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO, STATE_EM_ASSINATURA, STATE_EM_REVISAO,
    STATE_RASCUNHO, STATE_RETENCAO, STATE_SOLICITADO, VaultAccessLog, VaultDisposalRequest, VaultDisposalTerm,
    VaultDocument, VaultDocumentLifecycleLog, VaultDocumentPolicy, VaultDocumentVersion, VaultRetentionPolicy,
};
pub use whatsapp::{
    MANAGE_WHATSAPP_PERMISSION, WhatsappConnection, WhatsappMessage, WhatsappPolicy, WhatsappThread,
    WhatsappWebhookEvent,
};
// Domicílio Judicial Eletrônico for client companies (#82)
pub mod domicilio;
pub use domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioPolicy,
    DomicilioRepresentative,
};
