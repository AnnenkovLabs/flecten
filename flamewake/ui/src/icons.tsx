// The few icons: 20 px, 1.5 px strokes, round ends, one style. Colour comes from currentColor.
import type { ReactNode, SVGProps } from "react";

const Svg = ({ children, ...p }: SVGProps<SVGSVGElement> & { children: ReactNode }) => (
  <svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false" {...p}>
    {children}
  </svg>
);

export const Minimize = () => <Svg><path d="M5 13.5h10" /></Svg>;
export const Stop = () => <Svg><rect x="5.5" y="5.5" width="9" height="9" rx="2.5" /></Svg>;
export const Plus = () => <Svg><path d="M10 4.5v11M4.5 10h11" /></Svg>;
export const Down = () => <Svg><path d="M10 4v11M5.5 10.8 10 15.3l4.5-4.5" /></Svg>;
export const Up = () => <Svg><path d="M10 16V5M5.5 9.2 10 4.7l4.5 4.5" /></Svg>;
export const Mic = () => <Svg><rect x="7.5" y="3" width="5" height="9" rx="2.5" /><path d="M4.8 9.5a5.2 5.2 0 0 0 10.4 0M10 14.7V17" /></Svg>;
export const Check = () => <Svg><path d="m4.5 10.5 3.6 3.6 7.4-8" /></Svg>;
export const Cross = () => <Svg><path d="m5.5 5.5 9 9M14.5 5.5l-9 9" /></Svg>;
export const Eye = () => <Svg><path d="M2.5 10s2.7-5 7.5-5 7.5 5 7.5 5-2.7 5-7.5 5-7.5-5-7.5-5Z" /><circle cx="10" cy="10" r="2.2" /></Svg>;
export const EyeOff = () => <Svg><path d="M3 3.5l14 13M8.2 5.2A7.5 7.5 0 0 1 10 5c4.8 0 7.5 5 7.5 5a12 12 0 0 1-2.2 2.8M5.6 6.6A12 12 0 0 0 2.5 10s2.7 5 7.5 5c1 0 1.9-.2 2.7-.6" /></Svg>;
export const Link = () => <Svg><path d="M8.5 11.5a3 3 0 0 0 4.2 0l2.3-2.3a3 3 0 0 0-4.2-4.2l-.6.6M11.5 8.5a3 3 0 0 0-4.2 0L5 10.8A3 3 0 0 0 9.2 15l.6-.6" /></Svg>;
export const Chevron = () => <Svg><path d="m7.5 4.8 5 5.2-5 5.2" /></Svg>;

/** A blade of fire: the tip, upper left, is the point. Used for the one spark of the first evening. */
export const Blade = () => (
  <svg viewBox="0 0 30 40" width="30" height="40" aria-hidden="true" focusable="false" className="blade">
    <defs>
      <linearGradient id="bladeHeat" x1="0" y1="0" x2="0.62" y2="1">
        <stop offset="0" stopColor="#FFF4DC" />
        <stop offset="0.18" stopColor="#FFC06A" />
        <stop offset="0.5" stopColor="#FF7A2F" />
        <stop offset="0.82" stopColor="#D9480F" />
        <stop offset="1" stopColor="#7A1B0C" />
      </linearGradient>
    </defs>
    <path d="M1 1C4 11 19 14 27 27c2.6 4.4-2.6 11.6-8.8 11C9 37 1.5 26 1 1Z" fill="url(#bladeHeat)" stroke="#0B0706" strokeWidth="1.25" strokeLinejoin="round" />
  </svg>
);
