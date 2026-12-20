import { useId } from 'react';

import { legalWorkflowsText as text, PENDING_ATTORNEY_REVIEW } from '../../i18n/legalWorkflows';
import { Badge, cn } from '../ui';

export interface LegalWorkflowCatalogItem {
    key: 'revisao_contratual' | 'resposta_lgpd' | 'resumo_publicacoes';
    label: string;
    description: string;
    prompt_version: string;
    legal_review_status: string;
    requires_case: boolean;
    draft_disclaimer: string;
    default_prompt_hint: string;
}

export interface LegalWorkflowPickerProps {
    workflows: LegalWorkflowCatalogItem[];
    enabled: boolean;
    /** Selected `workflow_key`, or '' for a free-form question. */
    selectedKey: string;
    onSelect: (workflow: LegalWorkflowCatalogItem | null) => void;
    error?: string;
}

const optionBase = 'flex items-start gap-3 rounded-control border p-3 text-sm transition-colors';

function optionClass(selected: boolean, disabled: boolean) {
    if (disabled) {
        return cn(optionBase, 'cursor-not-allowed border-border bg-surface-subtle');
    }
    return cn(
        optionBase,
        'cursor-pointer bg-surface hover:border-primary',
        selected ? 'border-primary ring-2 ring-primary/30' : 'border-border-strong',
    );
}

function WorkflowBadges({ item, enabled }: { item: LegalWorkflowCatalogItem; enabled: boolean }) {
    const pendingReview = !enabled || item.legal_review_status === PENDING_ATTORNEY_REVIEW;
    return (
        <span className="mt-2 flex flex-wrap gap-1.5">
            <Badge data-workflow-version>
                {text.versionPrefix}
                {item.prompt_version}
            </Badge>
            <Badge tone="info" data-workflow-plan-approval>
                {text.planApprovalBadge}
            </Badge>
            {pendingReview && (
                <Badge tone="warning" data-workflow-pending-review>
                    {text.pendingReviewBadge}
                </Badge>
            )}
            {item.requires_case && (
                <Badge tone="gold" data-workflow-requires-case>
                    {text.requiresCaseHint}
                </Badge>
            )}
        </span>
    );
}

function WorkflowOption(props: {
    name: string;
    value: string;
    label: string;
    description: string;
    selected: boolean;
    disabled: boolean;
    onChange: () => void;
    item?: LegalWorkflowCatalogItem;
    enabled: boolean;
}) {
    const id = useId();
    return (
        <label htmlFor={id} className={optionClass(props.selected, props.disabled)} data-workflow-option={props.value}>
            <input
                id={id}
                type="radio"
                name={props.name}
                value={props.value}
                checked={props.selected}
                disabled={props.disabled}
                onChange={props.onChange}
                className="ax-focus-ring mt-0.5 size-4 shrink-0 accent-primary"
            />
            <span className="min-w-0">
                <span className="block font-medium text-foreground">{props.label}</span>
                <span className="block text-foreground-muted">{props.description}</span>
                {props.item && <WorkflowBadges item={props.item} enabled={props.enabled} />}
            </span>
        </label>
    );
}

function RolloutNotice() {
    return (
        <div
            role="note"
            data-workflow-rollout-notice
            className="rounded-control border border-border bg-surface-subtle px-3 py-2 text-xs text-foreground"
        >
            <p className="font-semibold">{text.rolloutNoticeTitle}</p>
            <p className="mt-1">{text.rolloutNoticeBody}</p>
        </div>
    );
}

function DraftDisclaimer({ disclaimer }: { disclaimer: string }) {
    return (
        <p
            role="note"
            data-workflow-draft-disclaimer
            className="rounded-control border border-warning/40 bg-warning-subtle px-3 py-2 text-xs text-warning-emphasis"
        >
            <span className="font-semibold">{text.draftNoticeLabel}: </span>
            {disclaimer}
        </p>
    );
}

function WorkflowOptions(props: {
    name: string;
    workflows: LegalWorkflowCatalogItem[];
    enabled: boolean;
    selected: LegalWorkflowCatalogItem | undefined;
    onSelect: (workflow: LegalWorkflowCatalogItem | null) => void;
}) {
    const { name, enabled, selected, onSelect } = props;
    return (
        <div className="grid gap-2 sm:grid-cols-2">
            <WorkflowOption
                name={name}
                value=""
                label={text.freeFormLabel}
                description={text.freeFormDescription}
                selected={!selected}
                disabled={false}
                onChange={() => onSelect(null)}
                enabled={enabled}
            />
            {props.workflows.map((item) => (
                <WorkflowOption
                    key={item.key}
                    name={name}
                    value={item.key}
                    label={item.label}
                    description={item.description}
                    selected={selected?.key === item.key}
                    disabled={!enabled}
                    onChange={() => onSelect(item)}
                    item={item}
                    enabled={enabled}
                />
            ))}
        </div>
    );
}

export function LegalWorkflowPicker({ workflows, enabled, selectedKey, onSelect, error }: LegalWorkflowPickerProps) {
    const name = useId();
    const errorId = `${name}-error`;
    const selected = enabled ? workflows.find((item) => item.key === selectedKey) : undefined;
    return (
        <fieldset
            className="flex flex-col gap-3"
            aria-describedby={error ? errorId : undefined}
            data-legal-workflow-picker
        >
            <legend className="text-sm font-semibold text-foreground">{text.sectionTitle}</legend>
            <p className="-mt-1 text-xs text-foreground-muted">{text.sectionHint}</p>
            {!enabled && <RolloutNotice />}
            <WorkflowOptions
                name={name}
                workflows={workflows}
                enabled={enabled}
                selected={selected}
                onSelect={onSelect}
            />
            {selected && selected.draft_disclaimer.trim() !== '' && (
                <DraftDisclaimer disclaimer={selected.draft_disclaimer} />
            )}
            {error && (
                <p id={errorId} role="alert" className="text-sm text-danger" data-workflow-error>
                    {error}
                </p>
            )}
        </fieldset>
    );
}
