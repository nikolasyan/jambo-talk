<script lang="ts">
  /**
   * Fundo de ruído que se mexe devagar e segue o mouse, com as cores do Jambo.
   *
   * Roda em WebGL, numa resolução reduzida e a 30 quadros por segundo, e
   * para quando a janela some. Com "reduzir animações" ligado no sistema,
   * fica parado. Não aparece durante a chamada, pra não pesar.
   */
  import { onMount } from "svelte";

  let canvas: HTMLCanvasElement;
  let host: HTMLDivElement;

  const VERTEX = "attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}";
  const FRAGMENT = [
    "precision mediump float;uniform vec2 uR;uniform vec2 uM;uniform float uT;uniform float uH;",
    "float h(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}",
    "float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1.,0.)),f.x),mix(h(i+vec2(0.,1.)),h(i+vec2(1.,1.)),f.x),f.y);}",
    "float fbm(vec2 p){return .5*n(p)+.25*n(p*2.03+1.7)+.125*n(p*4.1+9.2);}",
    "void main(){vec2 v=gl_FragCoord.xy/uR;vec2 asp=vec2(uR.x/uR.y,1.);vec2 p=v*asp;float t=uT*.05;",
    "vec2 m=uM*asp;vec2 d=p-m;float near=exp(-dot(d,d)/.06);",
    "float w=fbm(p*2.4+1.8*fbm(p*1.7+vec2(t,-t*.7)-d*near*1.4*uH)+vec2(t*.6,-t));",
    "vec3 col=vec3(.024,.012,.02)+(w-.5)*vec3(.07,.04,.055);",
    "vec3 pink=vec3(1.,.36,.49),red=vec3(.64,.07,.18),leaf=vec3(.31,.85,.56);",
    "for(int i=0;i<4;i++){float fi=float(i);vec2 c=vec2(.5+.4*sin(uT*.05*(1.+fi*.2)+fi*2.1),.5+.34*cos(uT*.043*(1.+fi*.15)+fi*1.3))*asp;c=mix(c,m,.18+.04*fi);float r=.2+.08*sin(fi*1.7+uT*.08);vec2 e=p-c;float g=exp(-dot(e,e)/(r*r));vec3 hue=i==2?leaf*.5:(i==1?red:pink);col+=hue*g*.12*(.7+.6*w);}",
    "col+=pink*near*uH*.16*(.6+w);",
    "col+=(h(gl_FragCoord.xy+fract(uT*3.7)*91.)-.5)*.03;",
    "float vig=smoothstep(1.3,.3,length((v-.5)*vec2(1.1,1.)));col*=mix(.6,1.,vig);",
    "gl_FragColor=vec4(max(col,0.),1.);}",
  ].join("\n");

  onMount(() => {
    const gl = canvas.getContext("webgl", { antialias: false, alpha: false, powerPreference: "low-power" });
    if (!gl) return;

    const shader = (type: number, src: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      return s;
    };
    const program = gl.createProgram()!;
    gl.attachShader(program, shader(gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(program, shader(gl.FRAGMENT_SHADER, FRAGMENT));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(program, "a");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const u = {
      R: gl.getUniformLocation(program, "uR"),
      M: gl.getUniformLocation(program, "uM"),
      T: gl.getUniformLocation(program, "uT"),
      H: gl.getUniformLocation(program, "uH"),
    };

    const reduce = matchMedia("(prefers-reduced-motion: reduce)");
    const t0 = performance.now();
    const mouse = { x: 0.5, y: 0.5, hover: 0 };
    const eased = { x: 0.5, y: 0.5, hover: 0 };
    let raf = 0;
    let last = 0;

    const draw = () => {
      const still = reduce.matches;
      const k = still ? 1 : 0.07;
      eased.x += (mouse.x - eased.x) * k;
      eased.y += (mouse.y - eased.y) * k;
      eased.hover += (mouse.hover - eased.hover) * (still ? 1 : 0.05);
      gl.uniform2f(u.R, gl.drawingBufferWidth, gl.drawingBufferHeight);
      gl.uniform2f(u.M, eased.x, eased.y);
      gl.uniform1f(u.T, still ? 40 : (performance.now() - t0) / 1000 + 40);
      gl.uniform1f(u.H, eased.hover);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
    const loop = (now: number) => {
      if (!document.hidden && now - last >= 32) {
        last = now;
        draw();
      }
      raf = requestAnimationFrame(loop);
    };
    const start = () => {
      cancelAnimationFrame(raf);
      if (reduce.matches) draw();
      else raf = requestAnimationFrame(loop);
    };
    const resize = () => {
      const w = canvas.clientWidth || 1;
      const h = canvas.clientHeight || 1;
      const s = Math.min(0.5, 640 / w);
      canvas.width = Math.max(64, Math.round(w * s));
      canvas.height = Math.max(64, Math.round(h * s));
      gl.viewport(0, 0, canvas.width, canvas.height);
      draw();
    };
    const move = (e: PointerEvent) => {
      const b = host.getBoundingClientRect();
      mouse.x = (e.clientX - b.left) / b.width;
      mouse.y = 1 - (e.clientY - b.top) / b.height;
      mouse.hover = 1;
      if (reduce.matches) draw();
    };
    const leave = () => {
      mouse.hover = 0;
      if (reduce.matches) draw();
    };

    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    const parent = host.parentElement ?? host;
    parent.addEventListener("pointermove", move);
    parent.addEventListener("pointerleave", leave);
    reduce.addEventListener("change", start);
    resize();
    start();

    return () => {
      cancelAnimationFrame(raf);
      observer.disconnect();
      parent.removeEventListener("pointermove", move);
      parent.removeEventListener("pointerleave", leave);
      reduce.removeEventListener("change", start);
    };
  });
</script>

<div class="noise" bind:this={host} aria-hidden="true">
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .noise {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
