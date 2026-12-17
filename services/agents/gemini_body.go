package agents

import (
	"context"
	"encoding/json"
	"math"
	"strconv"
)

var defaultThinking = map[Tier]string{TierFast: "low", TierBalanced: "medium", TierReasoning: "high"}

// interactionBody builds the Interactions API request for one model.
func interactionBody(model string, request *CompletionRequest) (map[string]any, error) {
	input, system, err := interactionInput(request.Turns)
	if err != nil {
		return nil, err
	}
	body := map[string]any{
		"model": model, "store": false, "input": input, "generation_config": generationConfig(request),
	}
	if system != "" {
		body["system_instruction"] = system
	}
	if format := responseFormat(request.Options); format != nil {
		body["response_format"] = format
	}
	if len(request.Tools) > 0 {
		body["tools"] = toolDeclarations(request.Tools)
	}

	return body, nil
}

func generationConfig(request *CompletionRequest) map[string]any {
	options := request.Options
	thinking := defaultThinking[request.Tier]
	if options.ThinkingLevel != nil {
		thinking = *options.ThinkingLevel
	}
	maxTokens := uint32(1024)
	if options.MaxOutputTokens != nil {
		maxTokens = *options.MaxOutputTokens
	}
	config := map[string]any{"thinking_level": thinking, "max_output_tokens": maxTokens}
	if options.Temperature != nil {
		// The shortest decimal of the float32 (0.2, not 0.20000000298023224).
		config["temperature"] = json.Number(strconv.FormatFloat(float64(*options.Temperature), 'f', -1, 32))
	}

	return config
}

func responseFormat(options Options) map[string]any {
	if options.ResponseMimeType == nil {
		return nil
	}
	format := map[string]any{"type": "text", "mime_type": *options.ResponseMimeType}
	if len(options.ResponseSchema) > 0 {
		format["schema"] = options.ResponseSchema
	}

	return format
}

func toolDeclarations(tools []ToolDefinition) []map[string]any {
	out := make([]map[string]any, len(tools))
	for i, tool := range tools {
		out[i] = map[string]any{
			"type": "function", "name": tool.Name, "description": tool.Description, "parameters": tool.Parameters,
		}
	}

	return out
}

// Embed asks the embedding model for one retrieval vector.
func (p *GeminiProvider) Embed(ctx context.Context, request *EmbeddingRequest) (*Embedding, error) {
	if !p.configured() {
		return nil, New(ErrNotConfigured)
	}
	if request.OutputDimensions == 0 || request.OutputDimensions > 2000 {
		return nil, New(ErrRequestInvalid)
	}
	ctx, cancel := context.WithTimeout(ctx, p.budget)
	defer cancel()
	httpRequest, err := p.request(EmbeddingURL+"/"+p.embeddingModel+":embedContent", embeddingBody(p.embeddingModel, request), p.budget)
	if err != nil {
		return nil, err
	}

	return p.embedResponse(ctx, httpRequest, request.OutputDimensions)
}

func embeddingBody(model string, request *EmbeddingRequest) map[string]any {
	taskType := "RETRIEVAL_DOCUMENT"
	if request.Purpose == PurposeQuery {
		taskType = "RETRIEVAL_QUERY"
	}

	return map[string]any{
		"model":                "models/" + model,
		"content":              map[string]any{"parts": []map[string]any{{"text": request.Text}}},
		"taskType":             taskType,
		"outputDimensionality": request.OutputDimensions,
	}
}

func (p *GeminiProvider) embedResponse(ctx context.Context, httpRequest HTTPRequest, dims uint16) (*Embedding, error) {
	response, err := p.send(ctx, httpRequest)
	if err != nil {
		return nil, err
	}
	if response.Status < 200 || response.Status >= 300 {
		return nil, classifyError(response)
	}
	values, err := parseEmbeddingValues(response.Body)
	if err != nil || len(values) != int(dims) {
		return nil, New(ErrInvalidResponse)
	}

	return &Embedding{Model: p.embeddingModel, Values: values}, nil
}

func parseEmbeddingValues(body []byte) ([]float32, error) {
	var payload struct {
		Embedding *struct {
			Values []float64 `json:"values"`
		} `json:"embedding"`
	}
	if err := json.Unmarshal(body, &payload); err != nil || payload.Embedding == nil || payload.Embedding.Values == nil {
		return nil, New(ErrInvalidResponse)
	}
	values := make([]float32, len(payload.Embedding.Values))
	for i, v := range payload.Embedding.Values {
		values[i] = float32(v)
		if math.IsInf(float64(values[i]), 0) {
			return nil, New(ErrInvalidResponse)
		}
	}

	return values, nil
}
