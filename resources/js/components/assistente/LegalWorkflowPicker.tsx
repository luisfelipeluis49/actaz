import { type ReactNode, useId, useRef } from 'react';

import { legalWorkflowsText as text, PENDING_ATTORNEY_REVIEW } from '../../i18n/legalWorkflows';
import { Reveal, Thumb, type ThumbTrail } from '../motion';
import { cn } from '../ui';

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

/** `card` is what was pressed, for what grows out of it. */
type Select = (workflow: LegalWorkflowCatalogItem | null, card?: HTMLElement) => void;

export interface LegalWorkflowPickerProps {
    workflows: LegalWorkflowCatalogItem[];
    enabled: boolean;
    /** Selected `workflow_key`, or '' for a free-form question. */
    selectedKey: string;
    onSelect: Select;
    error?: string;
}

/** What to know before choosing: the case it needs, the lawyers' review, the plan and its version. */
function WorkflowFacts({ item, enabled }: { item: LegalWorkflowCatalogItem; enabled: boolean }) {
    const pendingReview = !enabled || item.legal_review_status === PENDING_ATTORNEY_REVIEW;
    return (
        <span className="mt-auto block pt-3 text-xs leading-5 text-foreground-muted">
            <span className="flex flex-wrap gap-x-3 font-medium">
                {pendingReview && (
                    <span data-workflow-pending-review className="text-warning-emphasis">
                        {text.pendingReviewBadge}
                    </span>
                )}
                {item.requires_case && (
                    <span data-workflow-requires-case className="text-foreground">
                        {text.requiresCaseHint}
                    </span>
                )}
            </span>
            <span className="ax-dotted-line block">
                <span data-workflow-plan-approval>{text.planApprovalBadge}</span>
                <span data-workflow-version>
                    {text.versionPrefix}
                    {item.prompt_version}
                </span>
            </span>
        </span>
    );
}

type OptionProps = {
    name: string;
    value: string;
    selected: boolean;
    disabled?: boolean;
    trail: ThumbTrail;
    title?: string;
    className: string;
    onChoose: (option: HTMLElement) => void;
    children: ReactNode;
};

/** One choice of the group. The ring of the chosen one glides from one to the next. */
function WorkflowOption({ name, value, selected, disabled = false, trail, title, className, ...rest }: OptionProps) {
    const id = useId();
    const option = useRef<HTMLLabelElement>(null);
    return (
        <label
            ref={option}
            htmlFor={id}
            title={title}
            data-workflow-option={value}
            className={cn(
                'relative has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-3 has-[:focus-visible]:outline-ring',
                disabled ? 'cursor-not-allowed' : 'cursor-pointer',
                className,
            )}
        >
            <input
                id={id}
                type="radio"
                name={name}
                value={value}
                checked={selected}
                disabled={disabled}
                onChange={() => option.current && rest.onChoose(option.current)}
                className="sr-only"
            />
            {selected && (
                <Thumb
                    trail={trail}
                    className="pointer-events-none absolute -inset-px rounded-[1rem] border-2 border-accent"
                />
            )}
            {rest.children}
        </label>
    );
}

type GroupProps = { name: string; trail: ThumbTrail; enabled: boolean };

function WorkflowCard(props: GroupProps & { item: LegalWorkflowCatalogItem; selected: boolean; onSelect: Select }) {
    const { name, trail, enabled, item, selected, onSelect } = props;
    return (
        <WorkflowOption
            {...{ name, trail, selected }}
            value={item.key}
            disabled={!enabled}
            onChoose={(option) => onSelect(item, option)}
            className={cn(
                'flex flex-col rounded-[1rem] border border-border p-4 transition-colors duration-150',
                enabled ? 'bg-surface shadow-elev-1 hover:border-border-strong' : 'bg-surface-subtle',
            )}
        >
            <span className="text-sm leading-5 font-medium text-foreground">{item.label}</span>
            <span className="mt-1 text-[0.8125rem] leading-5 text-foreground-muted">{item.description}</span>
            <WorkflowFacts item={item} enabled={enabled} />
        </WorkflowOption>
    );
}

type OptionsProps = {
    name: string;
    workflows: LegalWorkflowCatalogItem[];
    enabled: boolean;
    selected: LegalWorkflowCatalogItem | undefined;
    onSelect: Select;
};

/** A free question is a pill beside the title; each workflow is a card that says what it does. */
function WorkflowOptions({ name, workflows, enabled, selected, onSelect }: OptionsProps) {
    const trail: ThumbTrail = useRef(null);
    return (
        <>
            <WorkflowOption
                {...{ name, trail }}
                value=""
                title={text.freeFormDescription}
                selected={!selected}
                onChoose={(option) => onSelect(null, option)}
                className={cn(
                    'ax-pill-clear inline-flex h-8 items-center rounded-[1rem] px-3.5 text-[0.8125rem] font-medium text-foreground',
                    enabled && 'sm:absolute sm:-top-7 sm:right-0',
                )}
            >
                {text.freeFormLabel}
            </WorkflowOption>
            <div className="grid gap-3 lg:grid-cols-3">
                {workflows.map((item) => (
                    <WorkflowCard
                        key={item.key}
                        {...{ name, trail, enabled, item, onSelect }}
                        selected={selected?.key === item.key}
                    />
                ))}
            </div>
        </>
    );
}

/** While the lawyers review them the workflows are one line: there is nothing to choose yet. */
function UnderReview({ children }: { children: ReactNode }) {
    return (
        <details>
            <summary className="ax-focus-ring w-fit cursor-pointer rounded-sm text-[0.8125rem] font-medium text-foreground-muted transition-colors duration-150 hover:text-foreground">
                {text.rolloutNoticeTitle}
            </summary>
            <div className="space-y-3 pt-3 pb-1">
                <p
                    role="note"
                    data-workflow-rollout-notice
                    className="max-w-2xl text-[0.8125rem] leading-5 text-foreground-muted"
                >
                    {text.rolloutNoticeBody}
                </p>
                {children}
            </div>
        </details>
    );
}

function DraftDisclaimer({ disclaimer }: { disclaimer: string }) {
    return (
        <Reveal role="note" data-workflow-draft-disclaimer className="text-[0.8125rem] leading-5 text-foreground-muted">
            <span className="font-medium text-foreground">{text.draftNoticeLabel}: </span>
            {disclaimer}
        </Reveal>
    );
}

/** The legal workflows as cards: one of them guides the agents, or none does. */
export function LegalWorkflowPicker({ workflows, enabled, selectedKey, onSelect, error }: LegalWorkflowPickerProps) {
    const name = useId();
    const errorId = `${name}-error`;
    const selected = enabled ? workflows.find((item) => item.key === selectedKey) : undefined;
    const options = <WorkflowOptions {...{ name, workflows, enabled, selected, onSelect }} />;
    return (
        <fieldset
            aria-describedby={error ? errorId : undefined}
            data-legal-workflow-picker
            className="relative min-w-0"
        >
            <legend className={cn(enabled ? 'text-[1.0625rem] leading-snug font-semibold text-foreground' : 'sr-only')}>
                {text.sectionTitle}
            </legend>
            {enabled ? (
                <div className="space-y-3">
                    <p className="mt-1.5 text-sm leading-relaxed text-foreground-muted">{text.sectionHint}</p>
                    {options}
                    {selected && selected.draft_disclaimer.trim() !== '' && (
                        <DraftDisclaimer disclaimer={selected.draft_disclaimer} />
                    )}
                </div>
            ) : (
                <UnderReview>{options}</UnderReview>
            )}
            {error && (
                <p id={errorId} role="alert" className="mt-3 text-sm text-danger" data-workflow-error>
                    {error}
                </p>
            )}
        </fieldset>
    );
}
