// Package sitesettings changes the firm's public identity and website
// assistant opt-in. Every change locks the firm row and re-checks its guards
// on the locked row, so two administrators never overwrite each other's
// transfer settings or re-enable what the other disabled.
package sitesettings

// Messages (pt-BR) of the identity settings.
const (
	MsgSaved                 = "Identificação pública salva."
	MsgNameLength            = "Use no máximo 160 caracteres no nome."
	MsgOABLength             = "Use no máximo 300 caracteres para as inscrições."
	MsgOABFormat             = "Informe uma inscrição válida por linha, com UF e número. Exemplo: SP 12345."
	MsgOABLimit              = "Informe até 10 inscrições."
	MsgEmail                 = "Informe um e-mail válido com até 254 caracteres."
	MsgPhone                 = "Informe um telefone válido com DDD."
	MsgAssistantAction       = "Escolha ativar ou desativar o assistente."
	MsgAssistantTransfer     = "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente."
	MsgAssistantStale        = "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente."
	MsgTransferMechanism     = "Selecione um mecanismo de transferência válido."
	MsgTransferLength        = "Use no máximo 300 caracteres para os países de destino."
	MsgDisableAssistantFirst = "Desative o assistente antes de alterar os dados de transferência internacional."
	MsgDisableErpAIFirst     = "Desative a IA no ERP e o assistente do site antes de alterar os dados de transferência internacional."
	MsgRevocationRequired    = "Mantenha um e-mail ou telefone para pedidos de revogação de consentimento."
)

// Refusal is a rule that stopped a change: the form field it belongs to and
// the pt-BR message. The handler answers it as a validation error (422).
type Refusal struct{ Field, Message string }
