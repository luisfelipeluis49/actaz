import { whatsappText } from '../../../i18n/whatsapp';
import CopyButton from '../../law/cases/CopyButton';
import { Notice, Section } from '../../ui';

const text = whatsappText.setup;

/** The address the Meta app has to call: what people paste there, so it has a button to copy it. */
export function WebhookAddress({ url }: { url: string }) {
    return (
        <Section title={text.addressTitle} className="max-w-3xl">
            <p className="text-sm text-foreground-muted">{text.addressHint}</p>
            <p className="mt-3 text-xs font-medium text-foreground-muted">{text.addressLabel}</p>
            <div className="mt-1 flex items-center gap-2">
                <code className="min-w-0 rounded-control bg-foreground/5 px-2 py-1 text-sm [overflow-wrap:anywhere]">
                    {url}
                </code>
                <CopyButton value={url} label={text.copy} done={text.copied} />
            </div>
        </Section>
    );
}

function Steps({ items }: { items: readonly string[] }) {
    return (
        <ol className="mt-3 list-decimal space-y-2 pl-5 text-sm">
            {items.map((step) => (
                <li key={step} className="[overflow-wrap:anywhere]">
                    {step}
                </li>
            ))}
        </ol>
    );
}

/** The short way, with the number that Meta lends for tests. */
export function TestNumberSteps() {
    return (
        <Section title={text.testTitle} className="max-w-3xl">
            <Notice tone="warning">{whatsappText.hints.dedicatedNumber}</Notice>
            <p className="mt-3 text-sm text-foreground-muted">{text.testIntro}</p>
            <Steps items={text.testSteps} />
        </Section>
    );
}

/** What to do at Meta and here, in order. */
export function SetupSteps() {
    return (
        <Section title={text.stepsTitle} className="max-w-3xl">
            <p className="text-sm text-foreground-muted">{text.sharedApp}</p>
            <Steps items={text.steps} />
        </Section>
    );
}
