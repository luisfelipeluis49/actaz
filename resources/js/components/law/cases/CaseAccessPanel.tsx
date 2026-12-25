import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { Lively } from '@/components/motion';
import { Avatar, Badge, Button, FormField, Input, Notice, Section, Select, useConfirm } from '@/components/ui';

import { accessText as text, levelLabels, levelMeanings, type OpenLevel } from '../../../i18n/case-access';
import { formatTimestampBR } from '../../../i18n/cases';
import FormFromButton, { FormEnd } from './FormFromButton';
import LevelChoice from './LevelChoice';
import PanelBlock from './PanelBlock';
import useRemoveMember from './useRemoveMember';

interface Person {
    user_id: number;
    name: string;
    reason: string;
    /** On the case, but suspended or without the right to see cases. */
    without_access: boolean;
    until: string | null;
}

/** Props built by `law::case_access::for_case`; `null` for a sealed case. */
export interface CaseAccess {
    level: OpenLevel;
    can_manage: boolean;
    people: Person[];
    candidates: { id: number; name: string }[];
}

interface Props {
    caseId: number;
    access: CaseAccess;
    /** The signed-in person, who is warned before they shut themselves out. */
    userId?: number;
}

function LevelForm({ caseId, current, onDone }: { caseId: number; current: OpenLevel; onDone: () => void }) {
    const [level, setLevel] = useState<OpenLevel>(current);
    const lowers = current === 'confidencial' && level === 'normal';
    const raises = current === 'normal' && level === 'confidencial';
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/confidencialidade`}
            method="patch"
            options={{ preserveScroll: true }}
            onSuccess={onDone}
            className="space-y-4"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <LevelChoice value={level} onChange={setLevel} error={errors.confidentiality_level} />
                    {raises && <p className="text-sm text-foreground-muted">{text.raising}</p>}
                    {lowers && (
                        <FormField
                            id="case-access-reason"
                            label={text.reason}
                            hint={text.reasonHint}
                            error={errors.reason}
                            required
                        >
                            <Input name="reason" maxLength={500} autoComplete="off" />
                        </FormField>
                    )}
                    <FormEnd onCancel={onDone}>
                        <Button type="submit" size="sm" loading={processing} loadingLabel={text.saving}>
                            {text.saveLevel}
                        </Button>
                    </FormEnd>
                </>
            )}
        </Form>
    );
}

function AddPerson({ caseId, access, onDone }: { caseId: number; access: CaseAccess; onDone: () => void }) {
    const options = access.candidates.map(({ id, name }) => ({ value: String(id), label: name }));
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/membros`}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={onDone}
            className="space-y-4"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <FormField id="case-access-user_id" label={text.person} error={errors.user_id} required>
                        <Select name="user_id" options={options} placeholder={text.choose} defaultValue="" />
                    </FormField>
                    <FormEnd onCancel={onDone}>
                        <Button type="submit" size="sm" loading={processing} loadingLabel={text.adding}>
                            {text.add}
                        </Button>
                    </FormEnd>
                </>
            )}
        </Form>
    );
}

function useRemove({ caseId, userId }: Props) {
    const confirm = useConfirm();
    const { remove, refused } = useRemoveMember(caseId);
    const ask = async ({ user_id, name }: Person) => {
        const sure = await confirm({
            title: text.removeTitle(name),
            description: user_id === userId ? text.removeSelf : text.removeHint,
            confirmLabel: text.remove,
            tone: 'danger',
        });
        if (sure) remove(user_id);
    };
    return { ask, refused };
}

/** Somebody else keeps an access of their own; the server has the same rule. */
const somebodyStays = (people: Person[], leaving: Person) =>
    people.some(
        ({ user_id, reason, without_access }) =>
            user_id !== leaving.user_id && !without_access && ['responsible', 'member'].includes(reason),
    );

function PersonLine({ person, onRemove }: { person: Person; onRemove?: () => void }) {
    return (
        <li className="flex items-center gap-3 py-2.5 text-sm">
            <Avatar name={person.name} size="md" />
            <div className="min-w-0 flex-1">
                <p className="font-medium text-foreground">{person.name}</p>
                <p className="text-xs text-foreground-muted tabular-nums">
                    {text.reasons[person.reason]}
                    {person.until && ` ${text.until(formatTimestampBR(person.until))}`}
                    {person.without_access && ` · ${text.withoutAccess}`}
                </p>
            </div>
            {onRemove && (
                <Button variant="ghost" size="sm" onClick={onRemove} aria-label={text.removeLabel(person.name)}>
                    {text.remove}
                </Button>
            )}
        </li>
    );
}

function PeopleList(props: Props) {
    const { people, can_manage: canManage } = props.access;
    const { ask, refused } = useRemove(props);
    const removable = (person: Person) => canManage && person.reason === 'member' && somebodyStays(people, person);
    return (
        <>
            {refused && (
                <Notice tone="danger" role="alert" className="mb-3">
                    {refused}
                </Notice>
            )}
            <Lively aria-label={text.people} className="mb-3 divide-y divide-border">
                {people.map((person) => (
                    <PersonLine
                        key={person.user_id}
                        person={person}
                        onRemove={removable(person) ? () => ask(person) : undefined}
                    />
                ))}
            </Lively>
        </>
    );
}

/** Who sees a case that is not sealed: its level, and by name everybody who sees a confidential one. */
export default function CaseAccessPanel(props: Props) {
    const { caseId, access } = props;
    const { level, can_manage: canManage } = access;
    return (
        <Section id="case-access" title={text.title} description={canManage ? undefined : text.readOnly}>
            <div className="divide-y divide-border">
                <PanelBlock
                    title={
                        <>
                            {text.level}{' '}
                            <Badge tone={level === 'normal' ? 'neutral' : 'info'}>{levelLabels[level]}</Badge>
                        </>
                    }
                >
                    <p className="mb-3 max-w-[75ch] text-sm leading-relaxed text-foreground-muted">
                        {levelMeanings[level]}
                    </p>
                    {canManage && (
                        <FormFromButton
                            button={text.changeLevel}
                            form={(close) => <LevelForm caseId={caseId} current={level} onDone={close} />}
                        />
                    )}
                </PanelBlock>
                {level === 'confidencial' && (
                    <PanelBlock title={text.people}>
                        <PeopleList {...props} />
                        {canManage && access.candidates.length > 0 && (
                            <FormFromButton
                                button={text.add}
                                form={(close) => <AddPerson caseId={caseId} access={access} onDone={close} />}
                            />
                        )}
                    </PanelBlock>
                )}
            </div>
        </Section>
    );
}
