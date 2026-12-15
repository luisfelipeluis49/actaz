package domicilio

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// Statutory window constants for Domicílio (#81 J4, J5).
const (
	CitationConfirmationBusinessDays = 3
	TacitCalendarDays                = 10
	JustificationTaskBusinessDays    = 2
	JustificationTaskTitle           = "Documentar justa causa para a não confirmação da citação eletrônica (art. 246, § 1º-B, CPC)"
)

// Facts holds pure inputs to decide what deadline or alert applies.
type Facts struct {
	CommunicationType string
	PublicLaw         bool
	PortalStatus      string
	SentOn            date.Date
	CienciaDueOn      *date.Date
	AwareOn           *date.Date
	Today             date.Date
}

// DecisionKind classifies the pure evaluation result.
type DecisionKind string

const (
	DecisionWait                 DecisionKind = "wait"
	DecisionCancelled            DecisionKind = "cancelled"
	DecisionDeadline             DecisionKind = "deadline"
	DecisionCitationNotConfirmed DecisionKind = "citation_not_confirmed"
)

// Decision is the output of Decide.
type Decision struct {
	Kind      DecisionKind
	Trigger   deadlines.TriggerKind
	Date      date.Date
	AlertOn   date.Date
	TaskDueOn date.Date
}

// Decide evaluates J4/J5 purely from Facts and the court calendar.
func Decide(facts Facts, cal deadlines.Calendar, court courtref.Ref) Decision {
	if facts.PortalStatus == models.DomicilioStatusCancelled {
		return Decision{Kind: DecisionCancelled}
	}
	tacitPortal := facts.PortalStatus == models.DomicilioStatusAutomatic
	if facts.AwareOn != nil && !tacitPortal {
		return explicitCiencia(facts.CommunicationType == models.DomicilioTypeCitation, *facts.AwareOn)
	}
	if facts.CommunicationType == models.DomicilioTypeCitation && !facts.PublicLaw {
		return privateCitationDecision(facts, cal, court)
	}

	return tacitDecision(facts, tacitPortal)
}

func explicitCiencia(citation bool, awareOn date.Date) Decision {
	trigger := deadlines.Intimation
	if citation {
		trigger = deadlines.ElectronicCitationConfirmed
	}

	return Decision{Kind: DecisionDeadline, Trigger: trigger, Date: awareOn}
}

func privateCitationDecision(facts Facts, cal deadlines.Calendar, court courtref.Ref) Decision {
	windowEnd := AddBusinessDays(cal, court, facts.SentOn, CitationConfirmationBusinessDays)
	if facts.CienciaDueOn != nil && facts.CienciaDueOn.Before(windowEnd) {
		windowEnd = *facts.CienciaDueOn
	}
	if !facts.Today.After(windowEnd) {
		return Decision{Kind: DecisionWait}
	}
	alertOn := windowEnd.AddDays(1)
	due := AddBusinessDays(cal, court, alertOn, JustificationTaskBusinessDays)

	return Decision{Kind: DecisionCitationNotConfirmed, AlertOn: alertOn, TaskDueOn: due}
}

func tacitDecision(facts Facts, tacitPortal bool) Decision {
	tacitOn := facts.SentOn.AddDays(TacitCalendarDays)
	if tacitPortal || facts.Today.After(tacitOn) {
		return Decision{Kind: DecisionDeadline, Trigger: deadlines.TacitElectronic, Date: facts.SentOn}
	}

	return Decision{Kind: DecisionWait}
}

// AddBusinessDays advances n business days after from using deadlines.IsExcluded.
func AddBusinessDays(cal deadlines.Calendar, court courtref.Ref, from date.Date, n int) date.Date {
	day := from
	counted := 0
	for guard := 0; counted < n && guard < 400; guard++ {
		day = day.AddDays(1)
		if !deadlines.IsExcluded(cal, court, day) {
			counted++
		}
	}

	return day
}
