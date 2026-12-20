import { CtaBand, DemoButton, FaqSection, LinkButton, Wrap } from '../../components/marketing/blocks';
import { HOME_FAQ } from '../../components/marketing/content';
import HeroDashboard from '../../components/marketing/HeroDashboard';
import {
    FlowSection,
    HomeIntro,
    ModulesShowcase,
    PhotoCards,
    SecurityPanel,
} from '../../components/marketing/HomeSections';
import MarketingLayout from '../../layouts/MarketingLayout';

function HomeHero() {
    return (
        <section className="mk-hero-themis relative text-(--mk-salvia)">
            <Wrap className="flex flex-col gap-8 pt-44 pb-28 lg:pt-52 lg:pb-30">
                <h1 className="mk-h1 m-0 max-w-[820px] text-[clamp(48px,6.6vw,96px)] leading-none">
                    Rigor de cartório, fluidez de software moderno.
                </h1>
                <p className="m-0 max-w-[540px] text-xl text-(--mk-muted-dark)">
                    Prazos, publicações, CRM, financeiro e agentes de IA revisáveis em um só sistema, feito para
                    escritórios brasileiros e para o sigilo que a advocacia exige.
                </p>
                <div className="flex flex-wrap gap-3">
                    <DemoButton />
                    <LinkButton href="/produtos" kind="ghost" className="min-h-[52px] px-7">
                        Conhecer a plataforma
                    </LinkButton>
                </div>
            </Wrap>
            <HeroDashboard />
        </section>
    );
}

/** Marketing home (#380): photo hero with product window, modules, flow, security, FAQ, CTA. */
export default function Home() {
    return (
        <MarketingLayout faqs={HOME_FAQ} headerTone="clear">
            <HomeHero />
            <HomeIntro />
            <PhotoCards />
            <ModulesShowcase />
            <FlowSection />
            <SecurityPanel />
            <FaqSection items={HOME_FAQ} />
            <CtaBand
                id="home-cta"
                band="mk-band-courthouse"
                title="Veja o ActaZ com os fluxos do seu escritório"
                text="Uma conversa online com dados fictícios, conforme o perfil do escritório, e todas as respostas sobre segurança e LGPD."
            />
        </MarketingLayout>
    );
}
