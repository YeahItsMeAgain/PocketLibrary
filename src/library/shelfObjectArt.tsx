import type {
  ShelfObjectKind,
  ShelfPictureStyle,
  ShelfPrintVariant,
} from "../platform";
import { pictureStyleOf } from "./shelfPicture";
import dragonBody from "./shelfObjectDragon.svg?raw";
import dragonDefs from "./shelfObjectDragonDefs.svg?raw";

/**
 * The shelf objects' art, as inline SVG.
 *
 * The geometry is the prototype's (`ordered.html`, variant B): the plant, the
 * candle and the toy car are its builders, and the skull is its traced
 * `<symbol>`. They are re-authored here so the app owns its own art and no
 * page DOM is copied.
 *
 * Rules from `docs/agents/shelf-object-art.md` that this file obeys:
 *
 * - **Flat planes, hard edges.** A small number of filled shapes, each with at
 *   most one linear gradient. No radial haze standing in for a reflection.
 * - **The case is 22–42 luminance.** A near-black body at ~20 disappears, so
 *   every body sits just above the case (floor ≥ 24) and the form lives in
 *   bright speculars: the candle's lit flank and melt well, the frame's gilt
 *   bead, the skull's bone planes.
 * - **Defs live at page level.** A `<symbol>` cannot carry a gradient or a
 *   clip for its `<use>` instance: Chromium renders zero opaque pixels. The
 *   gradients and the skull sprite are in {@link ShelfObjectSprite}, mounted
 *   once by the wall.
 * - **A lift is a drop-shadow, never an outline.** That rule lives in CSS;
 *   nothing here draws a box around the art.
 */

/** Gradients and the traced skull, mounted once per document. */
export function ShelfObjectSprite() {
  return (
    <svg
      className="shelf-object-sprite"
      width="0"
      height="0"
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        <linearGradient id="sogLeaf" x1="0.15" y1="1" x2="0.7" y2="0">
          <stop offset="0" stopColor="#1d3a26" />
          <stop offset="0.5" stopColor="#335f3d" />
          <stop offset="1" stopColor="#557f55" />
        </linearGradient>
        <linearGradient id="sogLeafHi" x1="0.1" y1="1" x2="0.6" y2="0">
          <stop offset="0" stopColor="#274c30" />
          <stop offset="0.55" stopColor="#487b50" />
          <stop offset="1" stopColor="#77a372" />
        </linearGradient>
        <linearGradient id="sogWax" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#2b2533" />
          <stop offset="0.18" stopColor="#1b1621" />
          <stop offset="0.62" stopColor="#100c15" />
          <stop offset="1" stopColor="#060409" />
        </linearGradient>
        <linearGradient id="sogFlame" x1="0" y1="1" x2="0" y2="0">
          <stop offset="0" stopColor="#e86a18" />
          <stop offset="0.55" stopColor="#ffab3d" />
          <stop offset="1" stopColor="#ffe39a" />
        </linearGradient>
        <linearGradient id="sogFlameInner" x1="0" y1="1" x2="0" y2="0">
          <stop offset="0" stopColor="#ffd166" />
          <stop offset="1" stopColor="#fff8d8" />
        </linearGradient>
        <linearGradient id="sogCarBody" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#38323f" />
          <stop offset="0.42" stopColor="#2a2531" />
          <stop offset="1" stopColor="#1b1720" />
        </linearGradient>

        {/* The skull: a potrace trace re-coloured into solid bone with an ink
            outline. The viewBox is the trace's measured ink bbox, not a square,
            so xMidYMax pins the chin to the box's bottom edge and a skull sits
            on the board instead of floating above it. */}
        <symbol
          id="sogSkull"
          viewBox="78.4345 81.4045 866.4103 861.3148"
          preserveAspectRatio="xMidYMax meet"
        >
          <path
            transform="translate(0,1024) scale(0.1,-0.1)"
            fill="#1a1020"
            d="M5144 9415 c-911 -94 -1836 -497 -2518 -1096 -652 -572 -1040 -1238 -1191 -2045 -86 -460 -81 -1229 11 -1525 3 -13 -15 -27 -73 -59 -368 -198 -631 -697 -583 -1106 38 -321 235 -585 560 -749 172 -87 342 -131 590 -155 302 -29 524 -94 602 -177 32 -34 58 -92 58 -131 0 -15 -16 -113 -35 -217 -48 -258 -65 -411 -65 -594 l0 -154 44 -42 c195 -187 664 -367 1276 -489 349 -70 516 -79 779 -41 420 61 1068 296 1448 524 189 113 198 120 201 168 2 22 -9 94 -24 159 -41 185 -64 330 -64 406 0 62 2 70 18 65 9 -2 69 -20 132 -40 168 -51 259 -68 405 -74 528 -21 944 251 1094 718 l22 65 78 32 c298 122 676 469 935 858 302 452 492 961 582 1554 21 140 30 634 15 796 -41 418 -138 759 -326 1134 -188 376 -400 667 -724 990 -345 344 -700 604 -1116 815 -413 210 -820 335 -1310 401 -156 22 -651 27 -821 9z"
          />
          <path
            transform="translate(0,1024) scale(0.1,-0.1)"
            fill="#ecd9b4"
            d="M5820 9209 c818 -69 1639 -462 2358 -1127 342 -318 635 -728 821 -1152 229 -524 293 -1084 195 -1717 -80 -521 -271 -1018 -542 -1413 -197 -288 -448 -544 -697 -711 l-90 -60 -7 93 c-20 248 -95 434 -274 669 l-86 114 6 75 c20 270 199 598 419 768 76 57 178 109 234 118 53 8 55 19 7 34 -76 25 -245 -18 -379 -96 -263 -153 -465 -511 -468 -829 -2 -129 3 -142 110 -310 93 -145 147 -255 179 -362 36 -118 38 -305 5 -428 -60 -229 -214 -425 -406 -519 -135 -67 -207 -81 -410 -81 -190 1 -184 0 -485 71 -97 24 -138 28 -260 28 -144 1 -146 1 -212 -32 -130 -64 -249 -239 -170 -250 12 -2 45 10 72 27 66 41 158 71 216 71 l46 0 -8 -43 c-19 -103 2 -319 49 -518 l14 -57 -66 -37 c-107 -60 -337 -170 -470 -224 -134 -55 -141 -55 -141 5 0 49 -49 405 -61 441 -18 57 -46 83 -89 83 -30 0 -43 -6 -59 -26 -27 -35 -27 -67 4 -261 14 -87 28 -203 31 -258 l7 -101 -119 -37 c-133 -41 -341 -97 -363 -97 -12 0 -13 37 -8 237 3 131 13 289 22 352 16 111 16 115 -3 140 -26 35 -73 40 -101 10 -45 -49 -70 -215 -78 -527 l-6 -242 -26 -8 c-36 -10 -427 -9 -438 1 -11 12 -6 312 7 422 6 50 23 141 36 203 31 137 29 162 -10 181 -26 12 -33 12 -55 0 -34 -19 -54 -64 -85 -185 -35 -138 -46 -243 -46 -431 0 -90 -3 -163 -6 -163 -16 0 -248 54 -371 87 l-143 38 0 158 c0 185 13 323 40 425 25 91 25 113 0 140 -23 24 -59 28 -92 11 -57 -31 -108 -297 -108 -570 0 -86 -3 -109 -14 -109 -49 0 -343 123 -440 185 -129 82 -120 63 -113 233 6 148 31 348 66 516 39 187 35 289 -14 385 -62 122 -259 236 -495 286 -39 8 -141 24 -227 35 -295 39 -421 72 -578 153 -215 112 -381 311 -429 517 -62 262 53 619 268 834 67 67 204 163 278 195 36 15 49 27 54 48 4 15 -3 108 -15 205 -58 470 -52 851 20 1263 134 769 458 1390 1005 1926 162 158 190 184 344 304 382 299 869 557 1335 708 540 175 988 230 1515 186z"
          />
          <path
            transform="translate(0,1024) scale(0.1,-0.1)"
            fill="#150d1a"
            fillRule="evenodd"
            d="M2594 6035 c-92 -16 -133 -30 -216 -71 -103 -50 -155 -89 -253 -189 -103 -104 -171 -211 -221 -345 -48 -127 -65 -216 -71 -370 -12 -327 92 -605 306 -821 174 -175 371 -259 606 -259 229 0 421 79 591 242 499 479 419 1355 -155 1702 -179 108 -387 148 -587 111z m-133 -212 c-321 -323 -383 -861 -147 -1264 57 -97 178 -225 269 -286 84 -56 219 -109 300 -119 31 -4 57 -10 57 -14 0 -4 -28 -13 -63 -19 -392 -68 -769 214 -879 656 -17 71 -22 117 -21 233 1 212 37 350 139 525 66 113 211 255 319 312 44 24 83 43 86 43 4 0 -23 -30 -60 -67z"
          />
          <path
            transform="translate(0,1024) scale(0.1,-0.1)"
            fill="#150d1a"
            fillRule="evenodd"
            d="M5597 5964 c-422 -76 -746 -403 -843 -849 -20 -97 -23 -331 -5 -420 50 -241 135 -406 293 -571 157 -163 339 -261 557 -299 319 -56 649 51 882 284 417 421 418 1144 3 1566 -235 238 -568 347 -887 289z m-134 -190 c-155 -129 -286 -379 -329 -624 -23 -133 -15 -373 16 -485 85 -313 290 -557 561 -671 45 -19 88 -34 97 -34 15 -1 15 -2 -2 -11 -24 -14 -147 -3 -246 22 -412 105 -700 532 -665 984 13 170 76 363 160 490 49 73 161 193 225 240 42 31 208 125 220 125 3 0 -14 -16 -37 -36z"
          />
          <path
            transform="translate(0,1024) scale(0.1,-0.1)"
            fill="#150d1a"
            fillRule="evenodd"
            d="M4077 4225 c-59 -22 -145 -84 -230 -164 -192 -183 -286 -383 -275 -584 6 -101 37 -172 109 -252 136 -148 279 -136 397 33 24 34 50 62 57 62 8 0 30 -24 48 -52 39 -62 96 -114 146 -135 53 -22 147 -20 201 4 50 22 115 88 136 138 79 190 -6 520 -193 754 -139 175 -273 241 -396 196z m-122 -271 c-62 -82 -96 -204 -96 -349 0 -113 15 -169 62 -227 24 -31 28 -41 19 -58 -27 -51 -86 -53 -141 -3 -64 58 -84 104 -84 198 0 142 61 271 193 407 72 75 88 86 47 32z"
          />
          <path
            fill="none"
            stroke="#1a1020"
            strokeWidth="10"
            strokeLinecap="round"
            d="M334.5 826L334.5 912M402 826L402 912M464.5 826L464.5 912M528 826L528 912"
          />
        </symbol>
      </defs>
      {/* The dragon on a skull's clips and gradients, kept beside the
          sprite for the same reason as the skull's: inline `<use>` cannot
          carry them, and every painted instance resolves them by id. */}
      <defs dangerouslySetInnerHTML={{ __html: dragonDefs }} />
    </svg>
  );
}

/** The plant: pot, soil, a handful of leaves and a stem. 72 × 212. */
function plantSVG() {
  return (
    <svg viewBox="0 0 72 212" aria-hidden="true">
      <g transform="scale(1.1613,1)">
        <path d="M9 145h44l-1.4 7H10.4z" fill="#2b2231" stroke="#8f7446" strokeOpacity="0.35" strokeWidth="0.6" />
        <path d="M12 151h38l-3.4 53c-.2 4.4-2.6 7-6.4 7H21.8c-3.8 0-6.2-2.6-6.4-7z" fill="#1d1724" />
        <path d="M12 151h38l-.5 5.4H12.5z" fill="#3a2c3c" />
        <path d="M12.6 152c-1.2 15-1 32 1.6 49" stroke="#5a4660" strokeWidth="1.1" opacity="0.5" fill="none" />
        <path d="M49.4 153c1.2 15 1 31-1.4 47" stroke="#0a070d" strokeWidth="1.8" opacity="0.75" fill="none" />
        <path d="M13 206h36" stroke="#000" strokeWidth="2" opacity="0.5" />
        <ellipse cx="31" cy="149" rx="17" ry="3.2" fill="#0c0810" />
        <path
          d="M31 149C29 116 27 92 23 58M31 149C33 114 34 90 35 68M31 149C30 122 32 100 39 84M30 149C27 124 23 108 18 94"
          stroke="#2c5636"
          strokeWidth="1.6"
          fill="none"
        />
        <path d="M30 126C20 121 11 108 7 92C18 96 26 105 31 118Z" fill="url(#sogLeaf)" />
        <path d="M29 108C16 103 6 88 5 70C18 78 26 92 30 102Z" fill="url(#sogLeafHi)" />
        <path d="M27 88C14 80 8 63 10 45C22 54 27 68 28 80Z" fill="url(#sogLeaf)" />
        <path d="M27 66C16 55 13 37 18 20C28 31 30 47 29 60Z" fill="url(#sogLeafHi)" />
        <path d="M31 50C29 32 32 16 39 4C46 18 44 36 36 50Z" fill="url(#sogLeaf)" />
        <path d="M36 64C45 47 54 36 62 31C62 47 52 61 40 71Z" fill="url(#sogLeafHi)" />
        <path d="M38 88C48 74 56 66 62 63C59 78 50 90 40 97Z" fill="url(#sogLeaf)" />
        <path d="M38 112C46 101 54 95 61 93C57 106 49 115 39 121Z" fill="url(#sogLeafHi)" />
        <path d="M38 133C44 126 50 123 56 122C52 131 46 137 38 140Z" fill="url(#sogLeaf)" />
        <path d="M22 100C27 91 32 85 37 82" stroke="#a9c79f" strokeWidth="0.45" opacity="0.45" fill="none" />
        <path d="M15 72C22 67 26 61 29 55" stroke="#a9c79f" strokeWidth="0.45" opacity="0.4" fill="none" />
        <path d="M35 20C35 33 34 44 32 55" stroke="#b4d3aa" strokeWidth="0.45" opacity="0.45" fill="none" />
        <path d="M46 43C53 48 58 56 60 64" stroke="#b4d3aa" strokeWidth="0.45" opacity="0.4" fill="none" />
        <path d="M44 74C50 79 55 86 57 93" stroke="#b4d3aa" strokeWidth="0.4" opacity="0.35" fill="none" />
        <path d="M37 145h13" stroke="#8f7446" strokeWidth="0.6" opacity="0.4" />
      </g>
    </svg>
  );
}

/** The candle: free.html's pillar, at its 32 × 100 viewBox. 28 × 88 declared. */
function candleSVG() {
  return (
    <svg viewBox="0 0 32 100" aria-hidden="true">
      <ellipse cx="16" cy="98.2" rx="11" ry="1.7" fill="#000" opacity="0.55" />
      <path
        d="M7.4 30 L6.5 96.6 C6.47 97.4 7 97.9 7.8 97.9 L24.2 97.9 C25 97.9 25.53 97.4 25.5 96.6 L24.6 30 Z"
        fill="url(#sogWax)"
      />
      <path d="M7.4 30.8 L6.7 96.2 C7.9 96.9 9 97.2 9.7 97.2 L9.6 30.4 Z" fill="#6b6076" opacity="0.34" />
      <path d="M7.9 32 L7.5 95.4" stroke="#b6aac2" strokeWidth="0.85" opacity="0.3" />
      <path d="M23.2 30.4 L23.3 97.2 C24.1 97 24.9 96.7 25.3 96.2 L24.5 30.4 Z" fill="#5c506d" opacity="0.7" />
      <path d="M24.3 32 L24.9 95.4" stroke="#8b7d9d" strokeWidth="0.55" opacity="0.4" />
      <path d="M6.9 92 C11.2 94 20.8 94 25.1 92 L25 96.6 C24.3 97.5 23.1 97.7 21.3 97.7 L10.7 97.7 C8.9 97.7 7.6 97.4 7.1 96.5 Z" fill="#070509" opacity="0.7" />
      <ellipse cx="16" cy="30" rx="9.3" ry="2.5" fill="#3d3549" />
      <ellipse cx="16" cy="30" rx="9.3" ry="2.5" fill="none" stroke="#07050b" strokeWidth="0.45" />
      <ellipse cx="16" cy="30.35" rx="7.5" ry="1.85" fill="#1b1622" />
      <ellipse cx="16" cy="30.55" rx="5.4" ry="1.15" fill="#08060c" />
      <path d="M8.7 30.9 C10.7 32.5 13.4 33.2 16 33.2 C18.6 33.2 21.3 32.5 23.3 30.9" stroke="#8b7f9f" strokeWidth="0.4" fill="none" opacity="0.4" />
      <path d="M16.1 29.9 C15.8 29.2 15.9 28.5 16.3 28" stroke="#1d1411" strokeWidth="0.9" fill="none" strokeLinecap="round" />
      <circle cx="16.4" cy="27.9" r="0.55" fill="#d4803c" opacity="0.85" />
      <ellipse cx="16.3" cy="21.4" rx="5" ry="6.2" fill="#f6c46a" opacity="0.07" />
      <g className="shelf-object-flame">
        <path d="M16.3 12.4 C14.4 15.6 13.4 18.2 13.5 20.1 C13.6 21.9 14.7 22.9 16.3 22.9 C17.9 22.9 18.9 21.9 19 20.1 C19.1 18.2 18.3 15.6 16.3 12.4 Z" fill="url(#sogFlame)" />
        <path d="M16.2 17.1 C15.4 18.7 15.1 20.1 15.2 21 C15.3 21.9 15.7 22.3 16.2 22.3 C16.7 22.3 17.1 21.9 17.2 21 C17.3 20.1 17 18.7 16.2 17.1 Z" fill="url(#sogFlameInner)" />
        <path d="M16.2 19.9 C15.9 20.5 15.9 21.2 16.2 21.7 C16.5 21.2 16.5 20.5 16.2 19.9 Z" fill="#fffbe8" opacity="0.9" />
      </g>
    </svg>
  );
}

/** The skull: B's traced art, seated on the box's bottom edge. 128 × 128. */
function skullSVG() {
  return (
    <svg viewBox="0 0 128 128" aria-hidden="true">
      <use href="#sogSkull" />
    </svg>
  );
}

/** The toy car: a dark body, a blue window, chrome bumpers and a lamp. 74 × 36. */
function carSVG() {
  return (
    <svg viewBox="0 0 74 36" aria-hidden="true">
      <ellipse cx="37" cy="34.4" rx="33" ry="2.6" fill="#000" opacity="0.62" />
      <ellipse cx="37" cy="34" rx="21" ry="1.5" fill="#000" opacity="0.5" />
      <path
        d="M4 27.6 L4 20.4 C4 17.2 5.9 15.6 9.2 15.1 L16.8 14.6 L22.2 7.6 C23.2 6.3 24.4 5.8 26.4 5.8 L41.4 5.8 C43.4 5.8 44.6 6.4 45.7 7.7 L51.2 14.7 L63.4 15.1 C67.8 15.4 70.4 17.4 70.4 20.7 L70.4 27.6 Z"
        fill="url(#sogCarBody)"
        stroke="#5a4e64"
        strokeWidth="1"
      />
      <path d="M23.6 13.9 L27.8 8.3 C28.4 7.5 29.1 7.2 30.2 7.2 L40.6 7.2 C41.7 7.2 42.4 7.5 43 8.3 L47 13.9 Z" fill="#4d6678" stroke="#263642" strokeWidth="0.7" />
      <path d="M28.7 8.6 L32 13.2 L36.2 13.2 L34.6 8.6 Z" fill="#6e8ca1" opacity="0.85" />
      <path d="M37.4 8.6 L38.4 13.2 L42.2 13.2 L39.6 8.6 Z" fill="#3f5a6a" />
      <path d="M9.4 17.2 C16 15.9 26 15.6 34 16.1" stroke="#ad9dbe" strokeWidth="0.9" fill="none" opacity="0.5" />
      <path d="M9.6 22.4 L64.6 22.6" stroke="#0e0a12" strokeWidth="0.7" opacity="0.55" />
      <path d="M5.2 25.4 C14 27.6 60 27.6 69.2 25.4" stroke="#8f7446" strokeWidth="0.55" fill="none" opacity="0.25" />
      <path d="M25.6 13.6 L45.4 13.6" stroke="#c9a86a" strokeWidth="0.6" opacity="0.55" />
      <path d="M13.4 16.4 L13.4 26.6 M58 16.2 L58 26.6" stroke="#0f0b13" strokeWidth="0.8" opacity="0.45" />
      <path d="M2.6 21.4 L6.4 21.2 M67.6 20.2 L71.6 20" stroke="#c9a86a" strokeWidth="1.5" strokeLinecap="round" opacity="0.85" />
      <circle cx="68.6" cy="18.4" r="2.6" fill="#f7e6b6" opacity="0.9" />
      <circle cx="68.6" cy="18.4" r="1.35" fill="#fffbe8" />
      <path d="M20.4 6.6 C28 5.7 38.4 5.6 46.2 6.7" stroke="#b4a4c4" strokeWidth="0.75" fill="none" opacity="0.5" />
      <circle cx="17.4" cy="28.6" r="7.2" fill="#0b0810" />
      <circle cx="17.4" cy="28.6" r="7.2" fill="none" stroke="#574d61" strokeWidth="1" />
      <circle cx="17.4" cy="28.6" r="4.1" fill="#2b2333" />
      <circle cx="17.4" cy="28.6" r="2.2" fill="#c8a35e" />
      <circle cx="16.6" cy="27.6" r="0.7" fill="#f0dca8" opacity="0.8" />
      <circle cx="56.6" cy="28.6" r="7.2" fill="#0b0810" />
      <circle cx="56.6" cy="28.6" r="7.2" fill="none" stroke="#574d61" strokeWidth="1" />
      <circle cx="56.6" cy="28.6" r="4.1" fill="#2b2333" />
      <circle cx="56.6" cy="28.6" r="2.2" fill="#c8a35e" />
      <circle cx="55.8" cy="27.6" r="0.7" fill="#f0dca8" opacity="0.8" />
      <path d="M17.4 21.4 C18.6 21.4 19.6 22.6 19.6 24.2" stroke="#7c6e8d" strokeWidth="0.8" fill="none" opacity="0.55" />
      <path d="M56.6 21.4 C57.8 21.4 58.8 22.6 58.8 24.2" stroke="#7c6e8d" strokeWidth="0.8" fill="none" opacity="0.55" />
    </svg>
  );
}

/**
 * The framed picture: a black frame with a gilt bead, a mat and a cat
 * silhouette. Built as a silhouette because at ~45 screen px the art window is
 * only ~33 px wide; fur and whiskers turn to mud.
 */
function frameSVG() {
  return (
    <svg viewBox="0 0 64 78" aria-hidden="true">
      <rect x="1.5" y="1.5" width="61" height="75" rx="1" fill="#12100f" />
      <rect x="2.8" y="2.8" width="58.4" height="72.4" rx="1" fill="#241e22" />
      <rect x="5.2" y="5.2" width="53.6" height="67.6" fill="none" stroke="#4b3d3e" strokeOpacity="0.7" strokeWidth="1" />
      <rect x="8.5" y="8.5" width="47" height="61" fill="#e8dcc2" />
      <rect x="10" y="10" width="44" height="58" fill="#2a1e26" />
      <rect x="10" y="10" width="44" height="58" fill="#ded0b2" />
      <path d="M10 52.5h44" stroke="#8f7446" strokeWidth="0.5" opacity="0.45" />
      <path d="M21.8 57.6C21.8 46 25.6 40 32 40C38.4 40 42.2 46 42.2 57.6Z" fill="#1a1220" />
      <circle cx="32" cy="29.8" r="9.4" fill="#1a1220" />
      <path d="M24.2 24.4L22.4 14.6L31 20.4Z M39.8 24.4L41.6 14.6L33 20.4Z" fill="#1a1220" />
      <path d="M42 54.4C48.8 52.8 49.4 45.8 45 44" stroke="#1a1220" strokeWidth="3.2" fill="none" strokeLinecap="round" />
      <circle cx="28.4" cy="28.9" r="1.9" fill="#c9a86a" />
      <circle cx="35.6" cy="28.9" r="1.9" fill="#c9a86a" />
      <path d="M32 32.4l-.8 1.1h1.6Z" fill="#8f7446" />
      <rect x="10" y="10" width="44" height="58" fill="none" stroke="#000" strokeOpacity="0.55" strokeWidth="1.2" />
      <path d="M4 4h56M4 4v70" stroke="#6b585a" strokeOpacity="0.55" strokeWidth="1" />
    </svg>
  );
}

/** The framed print, redrawn: a sitting cat in profile. */
function frameProfileSVG() {
  return (
    <svg viewBox="0 0 64 78" aria-hidden="true">
    <rect x="1.5" y="1.5" width="61" height="75" rx="1" fill="#12100f"/>
    <rect x="2.8" y="2.8" width="58.4" height="72.4" rx="1" fill="#241e22"/>
    <rect x="5.2" y="5.2" width="53.6" height="67.6" fill="none" stroke="#4b3d3e" strokeOpacity="0.7"/>
    <rect x="8.5" y="8.5" width="47" height="61" fill="#e8dcc2"/>
    <rect x="10" y="10" width="44" height="58" fill="#e3d3ae"/>
    <rect x="10" y="10" width="44" height="30" fill="#4a3b46"/>
    <rect x="10" y="39.4" width="44" height="0.7" fill="#8f7446" opacity="0.6"/>
    <rect x="10" y="61" width="44" height="7" fill="#c9b48a"/>
    <path d="M20.6 62.4
             C19.4 54 19.6 46.6 21.6 40.2
             C22.2 37.8 22.9 36.2 23.1 34.5
             C28.8 27.2 34.8 27.4 37.8 31.6
             C42.4 38 46.6 45.4 47.4 52.8
             C47.8 56.8 47.4 60.4 46.4 62.4Z" fill="#1a1220"/>
    <path d="M20.4 22.8L21.3 14.1L26.0 19.4L30.6 15.4L34.1 23.0A8.2 8.2 0 0 1 23.1 34.5C22.3 34.0 19.8 32.4 19.0 30.6C18.7 29.8 18.8 28.8 19.3 27.9C19.2 25.9 19.6 24.0 20.4 22.8Z" fill="#1a1220"/>
    <path d="M22.6 19.7L22.3 16.8L24.1 18.8Z" fill="#c9a86a" opacity="0.85"/>
    <path d="M21.0 27.6C22.2 28.4 23.6 28.6 24.8 28.2" stroke="#c9a86a" strokeWidth="0.9" fill="none" strokeLinecap="round"/>
    <path d="M19.15 29.5l1.8.6-1.2 1.1Z" fill="#c98a7a"/>
    <path d="M20.4 31.9L13.4 29.4M20.2 32.2L14 33" stroke="#8f7446" strokeWidth="0.55" opacity="0.85" strokeLinecap="round"/>
    <path d="M36.0 30.4C39.2 34.8 43.2 39.8 45.4 46.4" stroke="#c9a86a" strokeWidth="1.1" fill="none" strokeLinecap="round" opacity="0.9"/>
    <path d="M27.8 44.6C27.2 51 27.2 58.2 27.8 63.0" stroke="#e3d3ae" strokeWidth="1.1" opacity="0.75" fill="none" strokeLinecap="round"/>
    <path d="M45.6 58.2C42.8 63.2 36.2 64.7 29.6 64.3C24.8 64.7 22.0 63.6 20.8 62.0" stroke="#2e2138" strokeWidth="4" fill="none" strokeLinecap="round"/>
    <rect x="10" y="10" width="44" height="58" fill="none" stroke="#000" strokeOpacity="0.5"/>
    </svg>
  );
}

/** The framed print, redrawn: a cat asleep, curled round. */
function frameSleepSVG() {
  return (
    <svg viewBox="0 0 64 78" aria-hidden="true">
    <rect x="1.5" y="1.5" width="61" height="75" rx="1" fill="#12100f"/>
    <rect x="2.8" y="2.8" width="58.4" height="72.4" rx="1" fill="#241e22"/>
    <rect x="5.2" y="5.2" width="53.6" height="67.6" fill="none" stroke="#4b3d3e" strokeOpacity="0.7"/>
    <rect x="8.5" y="8.5" width="47" height="61" fill="#e8dcc2"/>
    <rect x="10" y="10" width="44" height="58" fill="#ded0b2"/>
    <path d="M41 27h5l-5 5h5M46 16h7l-7 7h7" stroke="#8f7446" strokeWidth="1.3" fill="none" strokeLinecap="round" strokeLinejoin="round"/>
    <path d="M16 60C14.6 48.6 22 40 32.6 39.4C44 38.8 51.6 46.4 51.4 56.4C51.3 62 47.6 65.4 41 66.2L24 66.4C19.4 66.2 16.8 64 16 60Z" fill="#1a1220"/>
    <path d="M32.8 42.2C35.8 41.1 38.6 41.1 41 42.2" stroke="#c9a86a" strokeWidth="1.2" fill="none" strokeLinecap="round" opacity="0.9"/>
    <path d="M34.6 40.8c.5 3 .3 6-.8 8.6M38.7 41.2c.7 3 .7 6.2 0 9" stroke="#3a2c3e" strokeWidth="1.6" strokeLinecap="round"/>
    <circle cx="21.4" cy="49.4" r="10" fill="#1a1220"/>
    <path d="M14.6 42.4L15.8 34.2L22.8 39.7Z" fill="#1a1220"/>
    <path d="M24.8 40.6L28.4 36.9L29.2 44Z" fill="#1a1220"/>
    <path d="M16.9 40.5L17.3 37.3L19.8 39.6Z" fill="#c98a7a"/>
    <path d="M26.6 41.7C28.4 45.4 28.8 51.4 26.6 57.6" stroke="#ded0b2" strokeWidth="1.1" opacity="0.7" fill="none" strokeLinecap="round"/>
    <path d="M16.2 49.9C17.8 50.9 19.6 51.1 21.2 50.5" stroke="#c9a86a" strokeWidth="1" fill="none" strokeLinecap="round"/>
    <path d="M13.1 54.5l1.7.5-1.1 1.1Z" fill="#c98a7a"/>
    <path d="M17.7 59.1c2.1 1.3 4.5 1.7 6.7 1.1M19.5 60.2l-.1.9M22.3 60.6l-.1.9" stroke="#e3d3ae" strokeWidth="0.8" opacity="0.65" fill="none" strokeLinecap="round"/>
    <path d="M48.6 57.6C44.6 63.2 36.8 66 28.6 65.4" stroke="#1a1220" strokeWidth="3.2" fill="none" strokeLinecap="round"/>
    <path d="M47.8 56.2C44.2 61.8 37 64.4 29.2 63.8" stroke="#ded0b2" strokeWidth="0.9" opacity="0.7" fill="none" strokeLinecap="round"/>
    <path d="M32.9 64.4c.2.6.2 1.2.1 1.6M40.1 63.4c.2.6.2 1.2.1 1.8" stroke="#c9a86a" strokeWidth="1.1" strokeLinecap="round"/>
    <rect x="10" y="10" width="44" height="58" fill="none" stroke="#000" strokeOpacity="0.5"/>
    </svg>
  );
}

/** The lantern: flat amber panes, a candle inside, and a flame group the flicker CSS moves. 56 x 110. */
function lanternSVG() {
  return (
    <svg viewBox="0 0 56 110" aria-hidden="true">
    <ellipse cx="28" cy="105" rx="20" ry="2.4" fill="#000" opacity="0.55"/>
    <path d="M20 19c0-10 3.6-15 8-15s8 5 8 15" fill="none" stroke="#171318" strokeWidth="3"/>
    <path d="M11 18h34l3 9H8Z" fill="#171318"/>
    <path d="M11 18h34l1 3.4H10Z" fill="#57455e"/>
    <rect x="8" y="27" width="40" height="66" fill="#e8a63c"/>
    <rect x="8" y="27" width="40" height="66" fill="#f2b95a" className="lantern-glowpane"/>
    <path d="M8 27h13v66H8Z" fill="#c97e22" opacity="0.55"/>
    <path d="M35 27h13v66H35Z" fill="#8f5a18" opacity="0.5"/>
    <path d="M23 62h10v31H23Z" fill="#241826"/>
    <ellipse cx="28" cy="62" rx="5" ry="1.6" fill="#3a2c3e"/>
    <g className="lantern-flame">
      <path d="M28 44c-3 4.4-4.4 7.4-4.2 10 .2 2.6 2 4 4.2 4s4-1.4 4.2-4C32.4 51.4 31 48.4 28 44Z" fill="#fff3c8"/>
      <path d="M28 50.4c-1.4 2.2-2 3.8-1.9 5.2.1 1.4.9 2.2 1.9 2.2s1.8-.8 1.9-2.2c.1-1.4-.5-3-1.9-5.2Z" fill="#ffab3d"/>
    </g>
    <path d="M28 57v5" stroke="#171318" strokeWidth="1.6" strokeLinecap="round"/>
    <path d="M8 27h3v66H8zM45 27h3v66h-3z" fill="#171318"/>
    <path d="M8 27h40" stroke="#171318" strokeWidth="3"/>
    <path d="M6 93h44l2 10H4Z" fill="#171318"/>
    <path d="M6 93h44l.8 3.4H5.2Z" fill="#57455e"/>
    <path d="M13 30v58" stroke="#fff3c8" strokeWidth="1.2" opacity="0.75"/>
    <path d="M17 30v58" stroke="#ffe9bb" strokeWidth="2" opacity="0.35"/>
    </svg>
  );
}

/** The hourglass: walnut caps, gilt sand, seated glass. 54 x 96. */
function hourglassSVG() {
  return (
    <svg viewBox="0 0 54 96" aria-hidden="true">
    <ellipse cx="27" cy="93.4" rx="20" ry="2.4" fill="#000" opacity="0.55"/>
    <rect x="6" y="4" width="42" height="7" rx="2" fill="#2b1d12"/>
    <rect x="6" y="4" width="42" height="3" rx="1.5" fill="#6b4630"/>
    <rect x="6" y="85" width="42" height="7" rx="2" fill="#2b1d12"/>
    <rect x="6" y="85" width="42" height="3" rx="1.5" fill="#6b4630"/>
    <path d="M10 11h34M10 85h34" stroke="#c9a86a" strokeWidth="1.2"/>
    <path d="M44 11v74M10 11v74" stroke="#4a2f22" strokeWidth="2.4"/>
    <g transform="translate(0 2)">
      <path d="M16.5 9H37.5C37 25 33.5 33 29.5 40.5c-.4 1.3-.7 2.4-1 5.5h-3c-.3-1.1-.6-2.2-1-5.5C20.5 33 17 25 16.5 9Z" fill="#cfe0dc" opacity="0.13" stroke="#cfe0dc" strokeWidth="1"/>
      <path d="M16.5 83H37.5C37 67 33.5 59 29.5 51.5c-.4-1.3-.7-2.4-1-5.5h-3c-.3 1.1-.6 2.2-1 5.5C20.5 59 17 67 16.5 83Z" fill="#cfe0dc" opacity="0.10" stroke="#cfe0dc" strokeWidth="1"/>
      <path d="M18.5 16h17c-1.2 11.4-4.4 19-8.5 27C22.9 35 19.7 27.4 18.5 16Z" fill="#c9a86a"/>
      <path d="M18.5 16h8.5l-1 10.6c-3.2-3.3-5-6.4-6-10.6Z" fill="#e3c58c"/>
      <path d="M27 43v25.1" stroke="#c9a86a" strokeWidth="1.1"/>
      <path d="M18 78c2.6-7 5.6-9.9 9-9.9s6.4 2.9 9 9.9Z" fill="#c9a86a"/>
      <path d="M21 78c1.8-4.6 3.8-6.9 6-6.9s4.2 2.3 6 6.9Z" fill="#e3c58c"/>
      <path d="M18.3 18c.6 3 1.1 6 1.4 9" stroke="#f4ecd2" strokeWidth="1.1" opacity="0.65" fill="none" strokeLinecap="round"/>
      <path d="M35.5 20c-.8 4.2-1.9 8.7-2.7 13.5" stroke="#0e0a12" strokeWidth="1" opacity="0.4" fill="none"/>
    </g>
    </svg>
  );
}

/** The alarm clock: cream face, near-black bells. 84 x 92. */
function alarmClockSVG() {
  return (
    <svg viewBox="0 0 84 92" aria-hidden="true">
    <ellipse cx="42" cy="89" rx="30" ry="2.6" fill="#000" opacity="0.55"/>
    <path d="M26 22L19 12M58 22l7-10" stroke="#1b1720" strokeWidth="2.4" strokeLinecap="round"/>
    <ellipse cx="16" cy="17" rx="10" ry="6" transform="rotate(-32 16 17)" fill="#1b1720" stroke="#574d61" strokeWidth="1.2"/>
    <ellipse cx="68" cy="17" rx="10" ry="6" transform="rotate(32 68 17)" fill="#1b1720" stroke="#574d61" strokeWidth="1.2"/>
    <ellipse cx="15" cy="15.4" rx="6" ry="2.6" transform="rotate(-32 15 15.4)" fill="#57455e"/>
    <ellipse cx="69" cy="15.4" rx="6" ry="2.6" transform="rotate(32 69 15.4)" fill="#57455e"/>
    <path d="M25 12c5-5.5 11-7.4 17-7.4S54 6.5 59 12" stroke="#c9a86a" strokeWidth="2.2" fill="none" strokeLinecap="round"/>
    <path d="M27 74l-7 13M57 74l7 13" stroke="#6b585a" strokeWidth="3.5" strokeLinecap="round"/>
    <circle cx="42" cy="52" r="34" fill="#1b1720" stroke="#6b585a" strokeWidth="2"/>
    <circle cx="42" cy="52" r="29" fill="#c9a86a"/>
    <circle cx="42" cy="52" r="26.5" fill="#e8dcc2"/>
    <path d="M42 28.5v4M42 71.5v4M18.5 52h4M61.5 52h4M25.4 35.4l2.8 2.8M58.6 35.4l-2.8 2.8M58.6 68.6l-2.8-2.8M25.4 68.6l2.8-2.8" stroke="#4a3b2a" strokeWidth="1.6" strokeLinecap="round"/>
    <path d="M42 52L42 37M42 52l11 7" stroke="#241826" strokeWidth="3" strokeLinecap="round"/>
    <path d="M42 52l-7-8" stroke="#8f4a2e" strokeWidth="2" strokeLinecap="round"/>
    <circle cx="42" cy="52" r="2.6" fill="#241826"/>
    <path d="M21.5 37.7C25.3 32.2 31.1 28.5 37.7 27.4" stroke="#fff8e6" strokeWidth="1.4" opacity="0.6" fill="none" strokeLinecap="round"/>
    </svg>
  );
}

/** The globe: tilted sphere, jagged land, brass meridian, walnut stand. 92 x 128. */
function globeSVG() {
  return (
    <svg viewBox="0 0 92 128" aria-hidden="true">
    <ellipse cx="46" cy="124" rx="30" ry="3" fill="#000" opacity="0.55"/>
    <path d="M18 116h56l4 7H14Z" fill="#2b1d12"/>
    <path d="M18 116h56l1.4 3H16.6Z" fill="#6b4630"/>
    <path d="M42 96h8v20h-8Z" fill="#2b1d12"/>
    <path d="M42 96h3.4v20H42Z" fill="#5c3d2a"/>
    <g transform="rotate(-16 46 50)">
      <path d="M46 2v10M46 88v10" stroke="#8f7446" strokeWidth="2.4" strokeLinecap="round"/>
      <circle cx="46" cy="50" r="38" fill="#2e4a44"/>
      <circle cx="46" cy="50" r="38" fill="none" stroke="#16211e" strokeWidth="1.4"/>
      <ellipse cx="46" cy="50" rx="15" ry="38" fill="none" stroke="#16211e" strokeWidth="0.8" opacity="0.5"/>
      <path d="M8.4 50h75.2" stroke="#16211e" strokeWidth="0.8" opacity="0.5"/>
      <path d="M22 34L28 24L34 20L38 24L35 28L40 30L37 36L31 38L30 44L24 42L20 38Z" fill="#9aa870"/>
      <path d="M54 28L62 22L70 26L72 34L66 36L68 42L60 44L55 38L52 32Z" fill="#b3a06a"/>
      <path d="M28 60L36 56L42 60L40 68L44 72L36 78L28 72L26 65Z" fill="#8b9a64"/>
      <path d="M58 60L66 58L70 64L64 70L57 66Z" fill="#9aa870"/>
      <path d="M15.5 36.5C18 28 22 23 28.5 20" stroke="#fdf6dd" strokeWidth="2.2" opacity="0.35" fill="none" strokeLinecap="round"/>
      <path d="M46 12c11 10 11 66 0 76" fill="none" stroke="#c9a86a" strokeWidth="2"/>
    </g>
    <path d="M42 94.6h19.2v3H42Z" fill="#2b1d12"/>
    </svg>
  );
}

/** The owl: ear tufts, amber disc eyes, scalloped belly, perched. 64 x 96. */
function owlSVG() {
  return (
    <svg viewBox="0 0 64 96" aria-hidden="true">
    <ellipse cx="32" cy="93" rx="22" ry="2.4" fill="#000" opacity="0.5"/>
    <path d="M4 88c14 4 42 4 56 0" stroke="#2b1d12" strokeWidth="5" strokeLinecap="round"/>
    <path d="M6 87c13 3 39 3 52 0" stroke="#6b4630" strokeWidth="2"/>
    <path d="M16 22L9 5l15 9Z" fill="#33231f"/>
    <path d="M48 22l7-17-15 9Z" fill="#33231f"/>
    <path d="M32 10c11 0 18 8 19.4 19 .4 3.4.2 7-.6 10.6C53 48 54 56.6 52 66c-2.4 11.4-10 19-20 19s-17.6-7.6-20-19c-2-9.4-1-18 1.2-26.4C12.4 36 12.2 32.4 12.6 29 14 18 21 10 32 10Z" fill="#33231f"/>
    <path d="M32 10c6.4 0 11.4 3 14.6 8-3.4 2.4-8.4 3.8-14.6 3.8S20.8 20.4 17.4 18C20.6 13 25.6 10 32 10Z" fill="#4a3428"/>
    <ellipse cx="32" cy="31" rx="15.5" ry="13.5" fill="#57402e"/>
    <ellipse cx="32" cy="31" rx="12.5" ry="10.5" fill="#6e5638"/>
    <circle cx="25.4" cy="30" r="5.2" fill="#e8a63c"/>
    <circle cx="38.6" cy="30" r="5.2" fill="#e8a63c"/>
    <circle cx="25.4" cy="30" r="2.2" fill="#120a10"/>
    <circle cx="38.6" cy="30" r="2.2" fill="#120a10"/>
    <circle cx="24" cy="28.4" r="0.9" fill="#fff3d0"/>
    <circle cx="37.2" cy="28.4" r="0.9" fill="#fff3d0"/>
    <path d="M29 36.6h6l-3 5Z" fill="#c9a86a"/>
    <path d="M20 54c8-4 16-4 24 0c0 5.3-8 5.3-8 0c0 5.3-8 5.3-8 0c0 5.3-8 5.3-8 0Z" fill="#8a6b46"/>
    <path d="M24 64c5.3-3.3 10.7-3.3 16 0c0 4.7-8 4.7-8 0c0 4.7-8 4.7-8 0Z" fill="#57402e"/>
    <path d="M13.4 42c-2 10-1.4 22 2.6 32 1-9 1-20-1-29-.4-1-.8-2-1.6-3Z" fill="#1f1512"/>
    <path d="M50.6 42c2 10 1.4 22-2.6 32-1-9-1-20 1-29 .4-1 .8-2 1.6-3Z" fill="#1f1512"/>
    <path d="M26 84v7M30 85v6M38 84v7M34 85v6" stroke="#c9a86a" strokeWidth="1.8" strokeLinecap="round"/>
    </svg>
  );
}

/**
 * The volcanic-stone dragon on a skull: charcoal planes, ember crystals, bat
 * wings rooted at the shoulders. 220 × 178; its markup and page-level defs are
 * kept as raw SVG beside this module so the large hand-drawn geometry is not
 * re-parsed as JSX on every paint.
 */
function dragonSVG() {
  return (
    <svg
      viewBox="0 0 220 178"
      aria-hidden="true"
      dangerouslySetInnerHTML={{ __html: dragonBody }}
    />
  );
}

/**
 * A framed photo: the frame kind's box and mat, with the reader's picture in
 * the print slot. CSS (`.object-photo-frame` in shelf-objects.css) carries the
 * finish, mat and glass; the picture's crop and pan ride inline styles, the
 * same background-position maths the Edit picture page drags.
 */
export function PhotoFrameArt({ picture }: { picture: ShelfPictureStyle }) {
  return (
    <div
      className="object-photo-frame"
      data-finish={picture.finish}
      data-mat={picture.mat ? "on" : "off"}
      aria-hidden="true"
    >
      <div className="object-photo-mat">
        <div
          className="object-photo-image"
          style={{
            backgroundImage: picture.imageDataUrl
              ? `url("${picture.imageDataUrl}")`
              : undefined,
            backgroundSize: `${picture.cropZoom}% auto`,
            backgroundPosition: `${picture.panX}% ${picture.panY}%`,
          }}
        />
      </div>
    </div>
  );
}

/**
 * The art for one object kind, sized by its declared box. A `frame` reads its
 * print variant; a `photo` reads its stored picture dressing.
 */
export function ShelfObjectArt({
  kind,
  printVariant,
  picture,
}: {
  kind: ShelfObjectKind;
  printVariant?: ShelfPrintVariant;
  picture?: Partial<ShelfPictureStyle> | null;
}) {
  switch (kind) {
    case "plant":
      return plantSVG();
    case "candle":
      return candleSVG();
    case "skull":
      return skullSVG();
    case "car":
      return carSVG();
    case "frame":
      if (printVariant === "profile") return frameProfileSVG();
      if (printVariant === "sleep") return frameSleepSVG();
      return frameSVG();
    case "lantern":
      return lanternSVG();
    case "hourglass":
      return hourglassSVG();
    case "alarmclock":
      return alarmClockSVG();
    case "globe":
      return globeSVG();
    case "owl":
      return owlSVG();
    case "dragon":
      return dragonSVG();
    case "photo":
      return <PhotoFrameArt picture={pictureStyleOf(picture)} />;
  }
}
