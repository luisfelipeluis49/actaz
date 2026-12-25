import { router } from '@inertiajs/react';

import { inicioText } from '../../i18n/inicio';
import { Badge, Button, Section } from '../ui';
import { HomeRow } from './HomeRow';

const text = inicioText.firstSteps;

export type FirstStep = { key: keyof typeof text.steps; done: boolean };

function Step({ step }: { step: FirstStep }) {
    const { title, body, href } = text.steps[step.key];
    return (
        <HomeRow
            href={href}
            title={title}
            detail={body}
            badge={step.done ? <Badge tone="success">{text.done}</Badge> : undefined}
        />
    );
}

/** Where a new firm begins (#519). The server ticks each step from the data and drops the list once all are done. */
export function FirstSteps({ steps }: { steps: FirstStep[] }) {
    const done = steps.filter((step) => step.done).length;
    const hide = () => router.post('/erp/primeiros-passos/ocultar', {}, { preserveScroll: true });
    return (
        <Section
            title={text.title}
            description={text.progress(done, steps.length)}
            actions={
                <Button variant="ghost" size="sm" onClick={hide}>
                    {text.hide}
                </Button>
            }
        >
            <ul className="divide-y divide-border">
                {steps.map((step) => (
                    <Step key={step.key} step={step} />
                ))}
            </ul>
        </Section>
    );
}
