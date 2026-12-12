// Package deadlines is the deterministic deadline engine (AGENTS.md rule 5):
// pure Go, no I/O, no clock, never an LLM.
//
// Every rule is documented, with the statutory text it implements, in
// docs/domain/deadlines.md. Changing any computation here requires bumping
// RuleVersion and adding tests that cite the rule.
package deadlines

import (
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"go.laravel.com/date"
)

// RuleVersion identifies the rule set that produced a stored calculation, so
// later rule changes never silently rewrite history.
//
// History (docs/domain/deadlines.md §2 "Rule versions"): .1 national calendar
// only; .2 per-court calendar (#25); .3 Lei 5.010/1966 Art. 62 in the higher
// courts (#98); .4 doubling warnings; .5 recess warning periods for
// substantive deadlines; .6 judicial vs extrajudicial substantive deadlines;
// .7 electronic citation trigger; .8 outage qualification, the "or" rule; .9
// earlier alternative when an outage postpones the start day; .10 civil-holiday
// flag (#100). 2026-12-04.1 doubling warnings tell legal from case-law bans
// (#103, I2); .2 partial hours postponing the end day (I8); .3 electronic
// citation: the 4th business day is never protracted (I5); .4 backward counting
// from a hearing (F4); .5 the same act via DJEN and a portal, the earlier date
// wins (F3); .6 STF and STJ warnings (#104); .7 Lei 5.010/1966 Art. 62 days
// also at the STF (#81 round 2, H4).
const RuleVersion = "2026-12-04.7"

// maxWalkDays bounds any day-by-day walk, so a misconfigured calendar can never
// loop forever.
const maxWalkDays = 20_000

// MaxLength is the longest deadline the engine accepts, in its own unit.
const MaxLength = 3_650

// STFSegment is the CNJ segment (J) of the Supremo Tribunal Federal.
const STFSegment = 1

// maxYear and minYear are the supported calendar range (the Rust engine's
// civil-date range, kept so stored calculations stay reproducible).
const (
	maxYear = 9999
	minYear = -9999
)

// minDate is the earliest supported date, the floor of a backward deadline's
// internal target.
var minDate = date.Date{Year: minYear, Month: 1, Day: 1}

// Error is a user-facing pt-BR reason a request was refused. A string type keeps
// the sentences capitalised and punctuated, as the screens show them.
type Error string

// Error implements error.
func (e Error) Error() string { return string(e) }

// The reasons a request is refused.
const (
	ErrProceduralRequiresBusinessDays = Error("Prazos processuais são contados em dias úteis (Art. 219 CPC).")
	ErrSubstantiveRequiresCalendar    = Error("Prazos materiais são contados em dias corridos, meses ou anos (Art. 132 do Código Civil).")
	ErrDoublingRequiresProcedural     = Error("A contagem em dobro só se aplica a prazos processuais (Arts. 180, 183, 186 e 229 CPC); prazos materiais, como decadência e prescrição, nunca são dobrados.")
	ErrInvalidLength                  = Error("O prazo deve ter entre 1 e 3650 unidades.")
	ErrDateOutOfRange                 = Error("A data calculada está fora do intervalo suportado.")
	ErrInvalidAlternateTrigger        = Error("A intimação pelo portal (Domicílio Judicial Eletrônico ou sistema do tribunal) só se combina com um prazo processual cujo marco inicial seja a disponibilização ou a publicação no DJe/DJEN.")
	ErrInvalidBackwardDeadline        = Error("A contagem para trás a partir de uma audiência vale só para prazos processuais em dias úteis, sem dobra.")
)

// Kind tells a procedural deadline (business days, Art. 219 CPC) from a
// substantive one (prescription or decadence, Código Civil Art. 132).
type Kind string

const (
	Procedural  Kind = "procedural"
	Substantive Kind = "substantive"
)

// Nature says whether a substantive deadline is met by filing a case in court
// or by an act outside court (#98, item 2).
type Nature string

const (
	// Judicial is met by filing a case, e.g. the decadência of the mandado de
	// segurança (Lei 12.016/2009, Art. 23). It is extended past any day without
	// court business (Art. 975 §1º CPC) and is the default.
	Judicial Nature = "judicial"
	// Extrajudicial is met outside court; it is extended only past weekends and
	// civil holidays (Código Civil Art. 132 §1º).
	Extrajudicial Nature = "extrajudicial"
)

// OrDefault reads an unset nature as Judicial, the reading of every substantive
// deadline stored before rule version 2026-12-03.6.
func (n Nature) OrDefault() Nature {
	if n == "" {
		return Judicial
	}

	return n
}

// Label is the pt-BR name of the nature.
func (n Nature) Label() string {
	if n.OrDefault() == Extrajudicial {
		return "extrajudicial"
	}

	return "judicial (ajuizamento)"
}

// TriggerKind is the event the count starts from.
type TriggerKind string

const (
	// Availability is the date the notice became available in the electronic
	// gazette (DJe/DJEN).
	Availability TriggerKind = "availability"
	// Publication is the publication date, already the first business day after
	// availability.
	Publication TriggerKind = "publication"
	// Intimation is an intimation such as an electronic consultation (Lei
	// 11.419/2006, Art. 5º §1º).
	Intimation TriggerKind = "intimation"
	// TacitElectronic is the date an electronic intimation was sent; it is deemed
	// received 10 calendar days later (Art. 5º §3º).
	TacitElectronic TriggerKind = "tacit_electronic"
	// Manual is a start day stated directly by the user.
	Manual TriggerKind = "manual"
	// ElectronicCitationConfirmed is the date the party confirmed receipt of an
	// electronic citation (CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B).
	ElectronicCitationConfirmed TriggerKind = "electronic_citation_confirmed"
	// BackwardFromEvent is the date of an event (a hearing) the act must precede:
	// the deadline is counted backwards from it (#103, F4).
	BackwardFromEvent TriggerKind = "backward_from_event"
)

// IsPortal reports triggers that come from an electronic portal rather than the
// DJe/DJEN gazette (#103, F3).
func (t TriggerKind) IsPortal() bool {
	return t == Intimation || t == TacitElectronic || t == ElectronicCitationConfirmed
}

// IsGazette reports triggers that come from the electronic gazette.
func (t TriggerKind) IsGazette() bool {
	return t == Availability || t == Publication
}

// AlternateTrigger is the second channel of the same act (#103, F3): the
// portal intimation when the act was also published in the DJEN. Both dates are
// computed and the earlier one is the fatal date.
type AlternateTrigger struct {
	Kind TriggerKind `json:"kind"`
	Date date.Date   `json:"date"`
}

// AdoptedChannel says which channel's date became the fatal date.
type AdoptedChannel string

const (
	ChannelPrimary   AdoptedChannel = "primary"
	ChannelAlternate AdoptedChannel = "alternate"
)

// ChannelComparison stores both channels' results with the calculation.
type ChannelComparison struct {
	Adopted              AdoptedChannel `json:"adopted"`
	PrimaryTriggerKind   TriggerKind    `json:"primary_trigger_kind"`
	PrimaryTriggerDate   date.Date      `json:"primary_trigger_date"`
	PrimaryFatalDate     date.Date      `json:"primary_fatal_date"`
	AlternateTriggerKind TriggerKind    `json:"alternate_trigger_kind"`
	AlternateTriggerDate date.Date      `json:"alternate_trigger_date"`
	AlternateFatalDate   date.Date      `json:"alternate_fatal_date"`
}

// LengthUnit is the unit a deadline is stated in.
type LengthUnit string

const (
	BusinessDays LengthUnit = "business_days"
	Days         LengthUnit = "days"
	Months       LengthUnit = "months"
	Years        LengthUnit = "years"
)

// DoubledReason is why a procedural deadline is doubled. Always chosen by the
// user, never inferred.
type DoubledReason string

const (
	PublicProsecutor         DoubledReason = "public_prosecutor"
	PublicTreasury           DoubledReason = "public_treasury"
	PublicDefender           DoubledReason = "public_defender"
	CoPartiesDistinctCounsel DoubledReason = "co_parties_distinct_counsel"
)

// LegalBasis is the article that doubles the deadline.
func (r DoubledReason) LegalBasis() string {
	return map[DoubledReason]string{
		PublicProsecutor:         "Art. 180 CPC",
		PublicTreasury:           "Art. 183 CPC",
		PublicDefender:           "Art. 186 CPC",
		CoPartiesDistinctCounsel: "Art. 229 CPC",
	}[r]
}

// Label is the pt-BR name of the party that benefits.
func (r DoubledReason) Label() string {
	return map[DoubledReason]string{
		PublicProsecutor:         "Ministério Público",
		PublicTreasury:           "Fazenda Pública",
		PublicDefender:           "Defensoria Pública",
		CoPartiesDistinctCounsel: "Litisconsortes com procuradores distintos",
	}[r]
}

// Request is one deadline to compute.
type Request struct {
	Kind        Kind
	TriggerKind TriggerKind
	TriggerDate date.Date
	Length      int
	Unit        LengthUnit
	// DoubledReason is empty when the deadline is not doubled.
	DoubledReason DoubledReason
	// SubstantiveNature applies to substantive deadlines only; empty means
	// Judicial. Ignored for procedural ones.
	SubstantiveNature Nature
	Court             courtref.Ref
	// SoftOffsetDays are business days between the internal target and the fatal
	// date.
	SoftOffsetDays int
	// Alternate is the portal intimation of the same act, when it also came
	// through the DJEN (#103, F3).
	Alternate *AlternateTrigger
}

// CalendarFrom is the first day the calendar must cover for this request:
// backward deadlines walk back from the event, and a portal trigger may come
// before the DJEN one. Loading less would drop holidays and give a later
// backward date (#103, F4).
func (r Request) CalendarFrom() date.Date {
	from := r.TriggerDate
	if r.Alternate != nil {
		from = earlier(from, r.Alternate.Date)
	}
	if r.TriggerKind == BackwardFromEvent {
		// N business days back, plus the Art. 220 recess and a year of holidays
		// and suspensions as margin.
		from = from.AddDays(-(r.Length*2 + 400))
	}

	return from
}

// StepKind classifies a line of the calculation trail.
type StepKind string

const (
	StepTrigger     StepKind = "trigger"
	StepPublication StepKind = "publication"
	StepStartDay    StepKind = "start_day"
	StepCounted     StepKind = "counted"
	StepSkipped     StepKind = "skipped"
	StepSuspended   StepKind = "suspended"
	StepPostponed   StepKind = "postponed"
	StepDoubled     StepKind = "doubled"
	StepFatal       StepKind = "fatal"
	StepSoftTarget  StepKind = "soft_target"
)

// Step is one line of the calculation trail (memória de cálculo). Descriptions
// are user-facing pt-BR.
type Step struct {
	Date        date.Date `json:"date"`
	Kind        StepKind  `json:"kind"`
	Description string    `json:"description"`
	LegalBasis  *string   `json:"legal_basis"`
}

// Warning is a caveat the user must read next to the date.
type Warning struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}

// Calculation is the engine's result and its memória de cálculo.
type Calculation struct {
	FatalDate date.Date `json:"fatal_date"`
	SoftDate  date.Date `json:"soft_date"`
	// StartDate is the excluded start day (dia do começo) after every adjustment.
	StartDate       date.Date  `json:"start_date"`
	PublicationDate *date.Date `json:"publication_date"`
	EffectiveLength int        `json:"effective_length"`
	Trail           []Step     `json:"trail"`
	Warnings        []Warning  `json:"warnings"`
	RuleVersion     string     `json:"rule_version"`
	// CalendarEntries are the per-court calendar entry revisions in force during
	// the calculation window (#25).
	CalendarEntries []EntryRef `json:"calendar_entries"`
	// Channels holds both channels' fatal dates when the request had an
	// alternate trigger (#103, F3).
	Channels *ChannelComparison `json:"channels"`
}

// HasWarning reports whether a warning with this code was raised.
func (c Calculation) HasWarning(code string) bool {
	for _, w := range c.Warnings {
		if w.Code == code {
			return true
		}
	}

	return false
}

func newCalculation(req Request) Calculation {
	return Calculation{
		FatalDate:       req.TriggerDate,
		SoftDate:        req.TriggerDate,
		StartDate:       req.TriggerDate,
		EffectiveLength: req.Length,
		Trail:           []Step{},
		Warnings:        []Warning{},
		RuleVersion:     RuleVersion,
		CalendarEntries: []EntryRef{},
	}
}

func (c *Calculation) warn(code, message string) {
	c.Warnings = append(c.Warnings, Warning{Code: code, Message: message})
}
