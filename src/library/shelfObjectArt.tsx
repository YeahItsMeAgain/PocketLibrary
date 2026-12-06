import type { ShelfObjectKind } from "../platform";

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
          <stop offset="0" stopColor="#3a3344" />
          <stop offset="0.18" stopColor="#2a2432" />
          <stop offset="0.62" stopColor="#1d1824" />
          <stop offset="1" stopColor="#120e18" />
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

/** The candle: a black pillar, a melt well, a wick and the flame. 50 × 176. */
function candleSVG() {
  return (
    <svg viewBox="0 0 50 176" aria-hidden="true">
      <path
        d="M5.4 18 L4.1 173.3 C4.05 174.4 4.7 175 5.7 175 L44.3 175 C45.3 175 45.95 174.4 45.9 173.3 L44.6 18 Z"
        fill="url(#sogWax)"
      />
      <path
        d="M5.4 18 L4.1 173.3 C4.05 174.4 4.7 175 5.7 175 L44.3 175 C45.3 175 45.95 174.4 45.9 173.3 L44.6 18 Z"
        fill="none"
        stroke="#08060c"
        strokeWidth="0.9"
      />
      <path d="M5.4 19 L4.4 172.4 C6.8 173.5 8.8 173.9 10 173.9 L9.8 18.6 Z" fill="#877b93" opacity="0.36" />
      <path d="M6.7 20.6 L5.9 170.8" stroke="#cbc0d6" strokeWidth="1.2" opacity="0.34" />
      <path d="M41.9 18.6 L42.1 173.9 C43.7 173.6 45 173 45.6 172.2 L44.4 18.6 Z" fill="#6f6383" opacity="0.7" />
      <path d="M44 20.8 L45.1 170.4" stroke="#a496b8" strokeWidth="0.8" opacity="0.42" />
      <path d="M4.8 166 C13 169.4 37 169.4 45.2 166 L45 173.1 C43.8 174.6 41.8 175 38.8 175 L11.2 175 C8.2 175 6 174.4 5 172.9 Z" fill="#0a0710" opacity="0.72" />
      <ellipse cx="25" cy="27" rx="16.5" ry="7.6" fill="#4a3344" opacity="0.22" />
      <ellipse cx="25" cy="18" rx="20.4" ry="4.1" fill="#4c4359" />
      <ellipse cx="25" cy="18" rx="20.4" ry="4.1" fill="none" stroke="#08060c" strokeWidth="0.7" />
      <ellipse cx="25" cy="18.5" rx="16.6" ry="3.05" fill="#262030" />
      <ellipse cx="25" cy="18.9" rx="12.2" ry="1.95" fill="#0b0810" />
      <path d="M9 19.6 C12.6 22.5 18.6 23.6 25 23.6 C31.4 23.6 37.4 22.5 41 19.6" stroke="#a496b8" strokeWidth="0.6" fill="none" opacity="0.4" />
      <path d="M11.4 18.4 C14.4 17 18.2 16.6 21.4 17 C23 17.2 23.8 17.8 23.6 18.6 C23.4 19.4 22.2 19.5 20.4 19.5 C16.9 19.5 13.7 19.4 11.4 18.4 Z" fill="#655a75" opacity="0.85" />
      <ellipse cx="25.4" cy="19.1" rx="8.6" ry="1.35" fill="#a5632e" opacity="0.2" />
      <ellipse cx="25.5" cy="18.7" rx="3.9" ry="0.75" fill="#e8b36c" opacity="0.2" />
      <path d="M25.3 17.8 C24.7 16.6 24.9 15.6 25.7 14.8" stroke="#2a1d17" strokeWidth="1.35" fill="none" strokeLinecap="round" />
      <circle cx="25.8" cy="14.6" r="0.85" fill="#d4803c" opacity="0.85" />
      <g className="shelf-object-flame">
        <path d="M25.7 0.9 C23.1 5.2 21.6 8.9 21.8 11.7 C22 14.4 23.5 15.7 25.6 15.7 C27.7 15.7 29 14.4 29.2 11.7 C29.4 8.9 28.3 5.2 25.7 0.9 Z" fill="url(#sogFlame)" />
        <path d="M25.6 6.6 C24.3 9.0 23.8 11.0 24 12.5 C24.2 13.8 24.8 14.4 25.6 14.4 C26.4 14.4 27 13.8 27.2 12.5 C27.4 11.0 26.9 9.0 25.6 6.6 Z" fill="url(#sogFlameInner)" />
        <path d="M25.6 10.8 C25.1 11.7 25.1 12.8 25.6 13.6 C26.1 12.8 26.1 11.7 25.6 10.8 Z" fill="#fffbe8" opacity="0.92" />
      </g>
      <path d="M5.5 37.2 C14 40.1 36 40.1 44.5 37.2" stroke="#c9a86a" strokeWidth="0.5" fill="none" opacity="0.15" />
      <path d="M5.5 41 C14 43.7 36 43.7 44.5 41" stroke="#c9a86a" strokeWidth="0.5" fill="none" opacity="0.08" />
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

/** The SVG for one object kind, sized by its declared box. */
export function ShelfObjectArt({ kind }: { kind: ShelfObjectKind }) {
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
      return frameSVG();
  }
}
