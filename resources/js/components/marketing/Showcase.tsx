import { Tab, TabList, TabPanel, Tabs } from '../ui';
import { ModulePreview } from './ModulePreview';
import { MODULES, type ProductModule } from './modules';
import { Container, SectionHeading } from './sections';

function ModuleCopy({ module }: { module: ProductModule }) {
    return (
        <div className="flex min-w-0 flex-col gap-5">
            <h3 className="font-serif text-3xl leading-tight text-balance text-foreground">{module.title}</h3>
            <p className="leading-relaxed text-foreground-muted">{module.summary}</p>
            <ul className="flex flex-col gap-4">
                {module.features.map((feature) => (
                    <li key={feature.title} className="border-l-2 border-accent pl-4">
                        <p className="font-medium text-foreground">{feature.title}</p>
                        <p className="text-sm text-foreground-muted">{feature.text}</p>
                    </li>
                ))}
            </ul>
        </div>
    );
}

/** Tabbed tour of the seven modules (M8 Tabs: roving tabindex, ←/→/Home/End). */
export default function Showcase() {
    return (
        <section aria-labelledby="modulos" className="py-20">
            <Container className="flex flex-col gap-10">
                <SectionHeading
                    id="modulos"
                    eyebrow="Módulos"
                    title="Um sistema para o escritório inteiro"
                    lead="Cada módulo usa os mesmos dados e as mesmas permissões. Os exemplos abaixo são a interface real do ActaZ com dados fictícios."
                />
                <Tabs defaultValue={MODULES[0].id} variant="glass" className="min-w-0">
                    <div className="max-w-full overflow-x-auto pb-1">
                        <TabList label="Módulos do ActaZ">
                            {MODULES.map((module) => (
                                <Tab key={module.id} value={module.id}>
                                    {module.label}
                                </Tab>
                            ))}
                        </TabList>
                    </div>
                    {MODULES.map((module) => (
                        <TabPanel
                            key={module.id}
                            value={module.id}
                            className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-8 pt-4 lg:grid-cols-[1fr_1.35fr] lg:items-start"
                        >
                            <ModuleCopy module={module} />
                            <ModulePreview module={module} />
                        </TabPanel>
                    ))}
                </Tabs>
            </Container>
        </section>
    );
}
