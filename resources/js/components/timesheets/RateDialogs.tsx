import { useForm } from '@inertiajs/react';

import { AgreedFeeInfo } from '../finance/AgreedFeeInfo';
import { bind } from '../finance/part-b/forms/bind';
import { FormDialog, WIDE } from '../finance/part-b/forms/FormDialog';
import { MoreOptions } from '../finance/part-b/forms/MoreOptions';
import { codeOf } from '../finance/part-b/ledger/CategoryDialogs';
import { optionsOf } from '../finance/part-b/ledger-types';
import { centsInput, parseBrlCents } from '../finance/part-b/money';
import { FormField, Input, Select } from '../ui';
import { type Band, type Member, RATES_URL } from './rates';

const CODE_LENGTH = 48;

type NewBandProps = { onClose: () => void; onSaved: () => void };

function NewBandDialog({ onClose, onSaved }: NewBandProps) {
    const form = useForm({ code: '', name: '' });
    const suggested = codeOf(form.data.name).slice(0, CODE_LENGTH);
    const submit = () => {
        form.transform((data) => ({ ...data, code: data.code || suggested }));
        form.post(`${RATES_URL}/faixas`, { preserveScroll: true, onSuccess: onSaved });
    };
    return (
        <FormDialog
            title="Nova faixa"
            description="Uma faixa reúne quem cobra a mesma tarifa, como sócios ou estagiários."
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Criar faixa"
        >
            <FormField label="Nome" error={form.errors.name} className={WIDE}>
                <Input maxLength={100} {...bind(form, 'name')} required />
            </FormField>
            <MoreOptions fields={['code']} errors={form.errors} summary="Código no histórico de aprovações">
                <FormField
                    label="Código"
                    hint="Letras minúsculas, números e sublinhado. Não muda depois."
                    error={form.errors.code}
                    className={WIDE}
                >
                    <Input
                        maxLength={CODE_LENGTH}
                        pattern="[a-z0-9_]+"
                        placeholder={suggested}
                        className="font-mono text-sm"
                        {...bind(form, 'code')}
                    />
                </FormField>
            </MoreOptions>
        </FormDialog>
    );
}

function RenameBandDialog({ band, onClose }: { band: Band; onClose: () => void }) {
    const form = useForm({ rate_band_id: band.id, name: band.name });
    const submit = () => form.post(`${RATES_URL}/faixas`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title="Renomear faixa"
            description={
                <>
                    O código <span className="font-mono">{band.code}</span> não muda, para preservar o histórico de
                    aprovações.
                </>
            }
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Salvar nome"
        >
            <FormField label="Nome" error={form.errors.name} className={WIDE}>
                <Input
                    maxLength={100}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    required
                />
            </FormField>
        </FormDialog>
    );
}

type MemberRateProps = { member: Member; bands: Band[]; onClose: () => void };

/** People write reais; the server keeps cents. */
function MemberRateDialog({ member, bands, onClose }: MemberRateProps) {
    const { default_hourly_rate_cents: cents } = member;
    const form = useForm({
        rate_band_id: String(member.rate_band_id),
        hourly_rate_cents: cents ? centsInput(cents) : '',
    });
    const { hourly_rate_cents: typed } = form.data;
    const rate = parseBrlCents(typed);
    const wrong = typed.trim() !== '' && rate === null;
    const submit = () => {
        form.transform((data) => ({
            membership_id: member.id,
            rate_band_id: Number(data.rate_band_id),
            hourly_rate_cents: rate ?? '',
        }));
        form.post(`${RATES_URL}/membros`, { preserveScroll: true, onSuccess: onClose });
    };
    return (
        <FormDialog
            title={`Tarifa de ${member.name}`}
            description="Vale para as próximas aprovações. O que já foi aprovado não muda."
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Salvar tarifa"
            disabled={wrong}
        >
            <FormField label="Faixa" error={form.errors.rate_band_id}>
                <Select {...bind(form, 'rate_band_id')} options={optionsOf(bands)} required />
            </FormField>
            <FormField
                label="Tarifa por hora (R$)"
                aside={<AgreedFeeInfo />}
                error={wrong ? 'Escreva um valor em reais, como 450,00.' : form.errors.hourly_rate_cents}
            >
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'hourly_rate_cents')} />
            </FormField>
        </FormDialog>
    );
}

/** What the person asked to do: each one is a dialog. */
export type RateTask = 'band' | { band: Band } | { member: Member };

type RateDialogsProps = { task: RateTask | null; bands: Band[]; onClose: () => void; onBand: () => void };

export function RateDialogs({ task, bands, onClose, onBand }: RateDialogsProps) {
    if (task === null) return null;
    if (task === 'band') return <NewBandDialog onClose={onClose} onSaved={onBand} />;
    if ('band' in task) return <RenameBandDialog band={task.band} onClose={onClose} />;
    return <MemberRateDialog member={task.member} bands={bands} onClose={onClose} />;
}
