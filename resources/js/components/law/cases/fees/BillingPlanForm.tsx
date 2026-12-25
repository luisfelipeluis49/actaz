import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { AgreedFeeInfo } from '@/components/finance/AgreedFeeInfo';
import { Button, FormField, Input, useToast } from '@/components/ui';

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { formatFinanceCents as money } from '../../../../i18n/finance-money';
import { FormEnd } from '../FormFromButton';
import {
    type BillingPlan,
    divide,
    type InstalmentInput,
    leftCents,
    type PauseInput,
    planInput,
    type PlanInput,
    typedCents,
} from './billing-plan';
import { datePt } from './types';
import { bigControl } from './ui';

type PlanForm = InertiaFormProps<PlanInput>;
type FieldsProps = { form: PlanForm; plan: BillingPlan };

const MAX_INSTALMENTS = 120;

/** The list with one of its rows changed. */
const withRow = <T,>(rows: T[], index: number, change: Partial<T>) =>
    rows.map((row, position) => (position === index ? { ...row, ...change } : row));

const without = <T,>(rows: T[], index: number) => rows.filter((_, position) => position !== index);

function ListError({ children }: { children?: string }) {
    if (!children) return null;
    return (
        <p role="alert" className="text-sm font-medium text-danger">
            {children}
        </p>
    );
}

function PauseRow({ form, pause, index }: { form: PlanForm; pause: PauseInput; index: number }) {
    const change = (part: Partial<PauseInput>) => form.setData('pauses', withRow(form.data.pauses, index, part));
    return (
        <li className="flex flex-wrap items-end gap-3">
            <FormField label={text.pauseFrom} className="min-w-40 flex-1">
                <Input
                    className={bigControl}
                    type="month"
                    required
                    value={pause.from_month}
                    onChange={(event) => change({ from_month: event.target.value })}
                />
            </FormField>
            <FormField label={text.pauseTo} className="min-w-40 flex-1">
                <Input
                    className={bigControl}
                    type="month"
                    value={pause.to_month}
                    onChange={(event) => change({ to_month: event.target.value })}
                />
            </FormField>
            <Button
                variant="ghost"
                aria-label={text.removePause(index + 1)}
                onClick={() => form.setData('pauses', without(form.data.pauses, index))}
            >
                Remover
            </Button>
        </li>
    );
}

function MonthFields({ form, plan }: FieldsProps) {
    const { data, errors, setData } = form;
    const addPause = () => setData('pauses', [...data.pauses, { from_month: '', to_month: '' }]);
    return (
        <div className="grid gap-4">
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField label={text.firstMonth} hint={text.firstMonthHint} error={errors.first_month}>
                    <Input
                        className={bigControl}
                        type="month"
                        required={plan.monthly_cents !== null}
                        min={plan.agreed_month ?? undefined}
                        value={data.first_month}
                        onChange={(event) => setData('first_month', event.target.value)}
                    />
                </FormField>
                <FormField label={text.lastMonth} hint={text.lastMonthHint} error={errors.last_month}>
                    <Input
                        className={bigControl}
                        type="month"
                        value={data.last_month}
                        onChange={(event) => setData('last_month', event.target.value)}
                    />
                </FormField>
            </div>
            {data.pauses.length > 0 && (
                <ul className="grid gap-3">
                    {data.pauses.map((pause, index) => (
                        <PauseRow key={index} form={form} pause={pause} index={index} />
                    ))}
                </ul>
            )}
            <ListError>{errors.pauses}</ListError>
            <Button variant="secondary" size="sm" className="justify-self-start" onClick={addPause}>
                {text.addPause}
            </Button>
            <p className="text-sm text-foreground-muted">{text.noProration}</p>
        </div>
    );
}

function DivideFields({ total, onDivide }: { total: bigint; onDivide: (parts: InstalmentInput[]) => void }) {
    const [count, setCount] = useState('2');
    const [first, setFirst] = useState('');
    const parts = Number(count);
    const ready = first !== '' && Number.isInteger(parts) && parts >= 1 && parts <= MAX_INSTALMENTS;
    return (
        <fieldset className="flex flex-wrap items-end gap-3">
            <legend className="mb-2 text-sm font-semibold text-foreground">{text.divide}</legend>
            <FormField label={text.divideCount} className="w-40">
                <Input
                    className={bigControl}
                    type="number"
                    min={1}
                    max={MAX_INSTALMENTS}
                    value={count}
                    onChange={(event) => setCount(event.target.value)}
                />
            </FormField>
            <FormField label={text.divideFirst} className="min-w-40">
                <Input
                    className={bigControl}
                    type="date"
                    value={first}
                    onChange={(event) => setFirst(event.target.value)}
                />
            </FormField>
            <Button
                variant="secondary"
                disabled={!ready || total < BigInt(parts)}
                onClick={() => onDivide(divide(total, parts, first))}
            >
                {text.divideAction}
            </Button>
        </fieldset>
    );
}

function InstalmentRow({ form, part, index }: { form: PlanForm; part: InstalmentInput; index: number }) {
    const { data, setData } = form;
    const change = (next: Partial<InstalmentInput>) => setData('instalments', withRow(data.instalments, index, next));
    return (
        <li className="flex flex-wrap items-end gap-3">
            <FormField label={text.instalmentDue(index + 1)} className="min-w-40 flex-1">
                <Input
                    className={bigControl}
                    type="date"
                    required
                    value={part.due_on}
                    onChange={(event) => change({ due_on: event.target.value })}
                />
            </FormField>
            <FormField label={text.instalmentAmount(index + 1)} aside={<AgreedFeeInfo />} className="min-w-40 flex-1">
                <Input
                    className={bigControl}
                    inputMode="decimal"
                    required
                    value={part.amount_brl}
                    onChange={(event) => change({ amount_brl: event.target.value })}
                />
            </FormField>
            <Button
                variant="ghost"
                aria-label={text.removeInstalment(index + 1)}
                onClick={() => setData('instalments', without(data.instalments, index))}
            >
                Remover
            </Button>
        </li>
    );
}

/** What was charged elsewhere, and equal parts of the rest. */
function FixedFeeFields({ form, left }: { form: PlanForm; left: bigint }) {
    const { data, errors, setData } = form;
    return (
        <>
            <FormField
                label={text.chargedBefore}
                aside={<AgreedFeeInfo />}
                hint={text.chargedBeforeHint}
                error={errors.charged_before_brl}
                className="max-w-sm"
            >
                <Input
                    className={bigControl}
                    inputMode="decimal"
                    value={data.charged_before_brl}
                    onChange={(event) => setData('charged_before_brl', event.target.value)}
                />
            </FormField>
            <DivideFields total={left} onDivide={(parts) => setData('instalments', parts)} />
        </>
    );
}

/** What the instalments add up to and must add up to, as they are typed. */
function InstalmentTotals({ form, left }: { form: PlanForm; left: bigint }) {
    const { data, setData } = form;
    const add = () => setData('instalments', [...data.instalments, { due_on: '', amount_brl: '' }]);
    return (
        <>
            <p role="status" className="text-sm tabular-nums">
                {text.left}: {money(left.toString())} · {text.sum}: {money(typedCents(data.instalments).toString())}
            </p>
            <Button variant="secondary" size="sm" className="justify-self-start" onClick={add}>
                {text.addInstalment}
            </Button>
        </>
    );
}

type GiveUpProps = { chosen: number[]; id: number; onChoose: (chosen: number[]) => void; children: string };

function GiveUp({ chosen, id, onChoose, children }: GiveUpProps) {
    const toggle = (checked: boolean) => onChoose(checked ? [...chosen, id] : chosen.filter((item) => item !== id));
    return (
        <label className="flex min-h-11 items-center gap-3 text-sm tabular-nums">
            <input
                className="ax-focus-ring size-5 shrink-0 accent-primary"
                type="checkbox"
                checked={chosen.includes(id)}
                onChange={(event) => toggle(event.target.checked)}
            />
            {children}
        </label>
    );
}

/** What another fee left owed. It is billed as it is, or given up. */
function EarlierInstalments({ form, plan }: FieldsProps) {
    const earlier = plan.instalments.filter(({ hold }) => hold === 'anterior');
    if (earlier.length + plan.unplanned.length === 0) return null;
    const { data, setData } = form;
    return (
        <fieldset className="grid gap-2">
            <legend className="mb-1 text-sm font-semibold text-foreground">{text.earlier}</legend>
            <p className="text-sm text-foreground-muted">{text.earlierHint}</p>
            {earlier.map((part) => (
                <GiveUp
                    key={part.id}
                    id={part.id}
                    chosen={data.given_up}
                    onChoose={(chosen) => setData('given_up', chosen)}
                >
                    {text.giveUp(text.instalmentNumber(part), money(part.amount_cents), datePt(part.due_on))}
                </GiveUp>
            ))}
            {plan.unplanned.map((rest) => (
                <GiveUp
                    key={`rest-${rest.version}`}
                    id={rest.version}
                    chosen={data.given_up_rests}
                    onChoose={(chosen) => setData('given_up_rests', chosen)}
                >
                    {text.giveUpRest(money(rest.amount_cents), rest.client)}
                </GiveUp>
            ))}
        </fieldset>
    );
}

function InstalmentFields({ form, plan }: FieldsProps) {
    const fixed = plan.fixed_cents !== null;
    const left = leftCents(plan, form.data.charged_before_brl);
    return (
        <div className="grid gap-4">
            {plan.fixed_client && <p className="text-sm">{text.plansOther(plan.fixed_client)}</p>}
            {fixed && <FixedFeeFields form={form} left={left} />}
            <ul className="grid gap-3">
                {form.data.instalments.map((part, index) => (
                    <InstalmentRow key={index} form={form} part={part} index={index} />
                ))}
            </ul>
            <ListError>{form.errors.instalments}</ListError>
            {fixed && <InstalmentTotals form={form} left={left} />}
            <EarlierInstalments form={form} plan={plan} />
        </div>
    );
}

type FormProps = { caseId: number; plan: BillingPlan; close: () => void };

export default function BillingPlanForm({ caseId, plan, close }: FormProps) {
    const form = useForm<PlanInput>(planInput(plan));
    const { notify } = useToast();
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/honorarios/cobranca`, {
            preserveScroll: true,
            onSuccess: close,
            onError: (errors) => notify({ tone: 'danger', title: text.failed, description: Object.values(errors)[0] }),
        });
    };
    return (
        <form onSubmit={submit} className="grid gap-6">
            {plan.bills_months && <MonthFields form={form} plan={plan} />}
            {plan.bills_instalments && <InstalmentFields form={form} plan={plan} />}
            <ListError>{form.errors.revision}</ListError>
            <FormEnd onCancel={close}>
                <Button type="submit" size="sm" disabled={form.processing}>
                    {text.save}
                </Button>
            </FormEnd>
        </form>
    );
}
