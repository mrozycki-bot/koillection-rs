// Run in the page: visits every page in every state and lists errors, wide pages, dead links and unlabelled controls.
(async()=>{const bad=[],seen=new Set(),wait=()=>new Promise(r=>setTimeout(r,0));addEventListener('error',e=>bad.push('ERR '+e.message));
for(const id of Object.keys(pages))for(const st of ['ok','empty','load','err'])for(const off of st==='ok'?[false,true]:[false]){ST.state=st;ST.off=off;ST.nojs=off;self.FORCE=id;const k=`${id}/${st}${off?'/off':''}: `;
try{draw()}catch(e){bad.push(k+e.message);continue}seen.add(document.title+id);
const de=document.documentElement,a=document.getElementById('app');if(de.scrollWidth>innerWidth)bad.push(k+'wide '+de.scrollWidth);
const mw=a.querySelector('main').getBoundingClientRect().right;a.querySelectorAll('main *').forEach(x=>{const r=x.getBoundingClientRect();if(r.width&&r.right>innerWidth+1&&!x.closest('.menu,.sr,.tabs,.sk,.cv,[style*="overflow-x"],.skip,.photos,svg'))bad.push(k+'out '+x.tagName+'.'+x.className+' '+Math.round(r.right))});
if(/undefined|\[object|NaN|null/.test(a.innerText))bad.push(k+'text '+a.innerText.match(/.{0,30}(undefined|\[object|NaN|null).{0,20}/)[0]);
a.querySelectorAll('a[href^="#"]').forEach(x=>{const h=x.getAttribute('href').slice(1);if(h!=='main'&&!pages[h])bad.push(k+'link '+h)});
a.querySelectorAll('[data-dlg]').forEach(x=>{if(!DLG[x.dataset.dlg])bad.push(k+'dialog '+x.dataset.dlg)});
a.querySelectorAll('button,a').forEach(x=>{if(!(x.textContent.trim()||x.getAttribute('aria-label')||x.querySelector('[aria-label]')))bad.push(k+'no name '+x.outerHTML.slice(0,80))});
a.querySelectorAll('input,select,textarea').forEach(x=>{if(!x.labels?.length&&!x.getAttribute('aria-label'))bad.push(k+'no label '+x.outerHTML.slice(0,80))});
if(a.querySelectorAll('h1').length!==1)bad.push(k+'h1 '+a.querySelectorAll('h1').length);}
ST.state='ok';ST.off=ST.nojs=false;for(const n in DLG){try{const h=DLG[n]();if(/undefined/.test(h))bad.push('dlg '+n)}catch(e){bad.push('dlg '+n+e.message)}}
self.FORCE=null;return [innerWidth,'drawn '+seen.size,Object.keys(pages).length,bad.length,...new Set(bad)].slice(0,60)})()
