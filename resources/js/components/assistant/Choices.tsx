import { type RefObject, useLayoutEffect, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import type { LegalWorkflowCatalogItem } from '../assistente/LegalWorkflowPicker';
import { cn } from '../ui/cn';
import { chipClass } from './ComposerField';
import { useLink } from './context';
import { IconButton } from './IconButton';
import { Icon } from './icons';
import { Room } from './rooms';
import type { LinkedCase } from './types';
import { Words } from './Words';

/** The name under which a pressed workflow card travels to its chip. */
export const WORKFLOW_FLIGHT = 'workflow';

type CaseChoiceProps = {
    cases: LinkedCase[];
    chosen: LinkedCase | null;
    onChoose: (chosen: LinkedCase | null) => void;
    field: RefObject<HTMLSelectElement | null>;
};

/** What the question is about: any case the person can see. The select lies over the chip that shows its choice. */
export function CaseChoice({ cases, chosen, onChoose, field }: CaseChoiceProps) {
    const sealed = Boolean(chosen?.is_sealed);
    return (
        <span className={cn(chipClass, 'ax-choice relative pr-2')} title={sealed ? text.composer.sealed : undefined}>
            <NavIcon
                name={sealed ? 'lock' : 'briefcase'}
                className={cn('size-3.5 shrink-0', chosen ? 'text-foreground-muted' : 'text-foreground')}
            />
            <Words about={String(chosen?.id ?? '')} className="ax-words font-medium">
                {chosen ? `${text.composer.context.case} ${chosen.label}` : text.composer.chooseCase}
            </Words>
            {sealed && <span className="shrink-0 text-foreground-muted">{text.composer.noAttachments}</span>}
            <Icon name="chevron" className="size-3.5 text-foreground-muted" />
            <select
                ref={field}
                name="legal_case_id"
                aria-label={text.composer.chooseCase}
                value={chosen?.id ?? ''}
                onChange={(event) => onChoose(cases.find(({ id }) => String(id) === event.target.value) ?? null)}
                className="ax-choice-field absolute inset-0 w-full cursor-pointer appearance-none rounded-full outline-none"
            >
                <option value="">{text.composer.noCase}</option>
                {cases.map(({ id, label }) => (
                    <option key={id} value={id}>
                        {label}
                    </option>
                ))}
            </select>
        </span>
    );
}

/** The workflow that guides the request. It comes out of the card that was pressed. */
export function WorkflowChip({ workflow, onRemove }: { workflow: LegalWorkflowCatalogItem; onRemove: () => void }) {
    const ref = useRef<HTMLSpanElement>(null);
    const { flights } = useLink();
    useLayoutEffect(() => {
        if (ref.current) flights.arrive(WORKFLOW_FLIGHT, ref.current);
    }, [flights]);
    return (
        <Room axis="inline" className="min-w-0">
            <span ref={ref} data-assistant="workflow" className={cn(chipClass, 'pr-0.5')}>
                <NavIcon name="checklist" className="size-3.5 shrink-0 text-foreground-muted" />
                <Words about={workflow.key} className="ax-words font-medium">
                    {workflow.label}
                </Words>
                <IconButton
                    icon="close"
                    label={text.composer.removeWorkflow}
                    onClick={onRemove}
                    className="size-6 [&_svg]:size-3"
                />
            </span>
        </Room>
    );
}
