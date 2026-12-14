package events

import "github.com/luisfelipeluis49/actaz/models"

// OpportunityStageChanged is dispatched when an opportunity moves between funnel stages.
type OpportunityStageChanged struct {
	FirmID        int64
	OpportunityID int64
	FromStageID   int64
	ToStageID     int64
}

// OpportunityWon is dispatched when an opportunity enters the firm's won stage.
type OpportunityWon struct {
	FirmID        int64
	OpportunityID int64
}

// OpportunityLost is dispatched when an opportunity enters the firm's lost stage.
type OpportunityLost struct {
	FirmID        int64
	OpportunityID int64
}

// ProposalChanged is dispatched on proposal creation, confirmation, issuance, or resolution.
type ProposalChanged struct {
	FirmID        int64
	OpportunityID int64
	ProposalID    int64
	ActorUserID   *int64
	Kind          models.ProposalEventKind
}
