package events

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
