import { HOME_FAQ } from '../../components/marketing/content';
import Hero from '../../components/marketing/Hero';
import { SecurityBand, TrustStrip } from '../../components/marketing/HomeSections';
import { CtaBand, FaqSection } from '../../components/marketing/sections';
import Showcase from '../../components/marketing/Showcase';
import MarketingLayout from '../../layouts/MarketingLayout';

/** ActaZ marketing home (#210): hero, architecture pillars, module showcase, security, FAQ, CTA. */
export default function Home() {
    return (
        <MarketingLayout faqs={HOME_FAQ}>
            <Hero />
            <TrustStrip />
            <Showcase />
            <SecurityBand />
            <FaqSection items={HOME_FAQ} />
            <CtaBand />
        </MarketingLayout>
    );
}
