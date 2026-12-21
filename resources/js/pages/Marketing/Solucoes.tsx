import { CtaBand, Wrap } from '../../components/marketing/blocks';
import { AreasSection, PlansSection, TeamsSection } from '../../components/marketing/SolucoesSections';
import MarketingLayout from '../../layouts/MarketingLayout';

function SolutionsHero() {
    return (
        <section className="mk-dark pt-20 lg:pt-36 pb-64">
            <Wrap className="flex flex-wrap items-end gap-x-20 gap-y-8">
                <h1 className="mk-h1 m-0 flex-[1_1_640px]">Do advogado autônomo ao escritório com várias áreas</h1>
                <p className="m-0 flex-[1_1_340px] text-[19px] text-(--mk-muted-dark)">
                    O ActaZ cresce com o escritório: permissões por área, cliente e processo, e os mesmos dados do
                    primeiro ao centésimo usuário.
                </p>
            </Wrap>
        </section>
    );
}

/** /solucoes: plans by size (all "Sob consulta"), tools per practice area and team routines. */
export default function Solucoes() {
    return (
        <MarketingLayout>
            <SolutionsHero />
            <PlansSection />
            <AreasSection />
            <TeamsSection />
            <CtaBand
                id="solucoes-cta"
                band="mk-band-paulista"
                title="Montamos a demonstração com o perfil do seu escritório"
            />
        </MarketingLayout>
    );
}
