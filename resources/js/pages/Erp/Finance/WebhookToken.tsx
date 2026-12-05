import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { paymentChargeText as t } from '../../../i18n/finance';

type Props = { firm: { name: string }; token: string; webhook_url: string };

const buttonClass =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-medium hover:bg-slate-100';

export default function WebhookToken({ firm, token, webhook_url }: Props) {
    const [copied, setCopied] = useState(false);
    async function copy() {
        if (!navigator.clipboard) return;
        await navigator.clipboard.writeText(token);
        setCopied(true);
    }

    return (
        <ErpLayout firmName={firm.name} title={t.tokenTitle} compact>
            <Head title={`${t.tokenTitle} · ActaZ`} />
            <main className="mx-auto grid max-w-3xl gap-4 p-4">
                <section
                    aria-labelledby="webhook-token-title"
                    className="grid gap-3 rounded-lg border border-amber-400 bg-amber-50 p-4"
                >
                    <h1 id="webhook-token-title" className="text-xl font-semibold">
                        {t.tokenTitle}
                    </h1>
                    <p>{t.tokenNotice}</p>
                    <label className="grid gap-1 text-sm font-medium">
                        {t.notificationUrl}
                        <code className="break-all rounded bg-white p-3 font-normal">{webhook_url}</code>
                    </label>
                    <label className="grid gap-1 text-sm font-medium">
                        {t.token}
                        <code className="break-all rounded bg-white p-3 font-normal">{token}</code>
                    </label>
                    <button type="button" className={buttonClass} onClick={copy}>
                        {copied ? t.copied : t.copyToken}
                    </button>
                    <span aria-live="polite" className="sr-only">
                        {copied ? t.copied : ''}
                    </span>
                    <p className="text-sm">{t.tokenOneTime}</p>
                    <Link className={buttonClass} href="/erp/financeiro/cobrancas">
                        {t.backToCharges}
                    </Link>
                </section>
            </main>
        </ErpLayout>
    );
}
