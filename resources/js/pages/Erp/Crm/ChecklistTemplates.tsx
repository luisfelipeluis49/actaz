import { Head } from '@inertiajs/react';
import { ChecklistTemplateForm } from '../../../components/crm/ChecklistTemplateForm';
import type { Template } from '../../../components/crm/useChecklistTemplateForm';
import { checklistText as text, practiceAreas } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

export default function ChecklistTemplates({ firm, templates }: { firm: { name: string }; templates: Template[] }) {
    return (
        <ErpLayout firmName={firm.name} title={text.templates}>
            <Head title={text.templates} />
            <div className="mx-auto max-w-4xl space-y-4">
                <p className="text-sm text-foreground-muted">{text.templateHelp}</p>
                {templates.map((template) => (
                    <details
                        key={template.id}
                        className="rounded-card border border-border bg-surface p-4 text-foreground shadow-elev-1"
                    >
                        <summary className="ax-focus-ring cursor-pointer rounded-sm font-medium">
                            {template.name} ·{' '}
                            {template.practice_area ? practiceAreas[template.practice_area] : text.anyArea}
                        </summary>
                        <div className="mt-4">
                            <ChecklistTemplateForm template={template} />
                        </div>
                    </details>
                ))}
                <section
                    aria-labelledby="new-checklist-template"
                    className="space-y-4 rounded-card border border-border bg-surface p-4 text-foreground shadow-elev-1"
                >
                    <h2 id="new-checklist-template" className="font-serif text-xl leading-tight">
                        {text.newTemplate}
                    </h2>
                    <ChecklistTemplateForm />
                </section>
            </div>
        </ErpLayout>
    );
}
