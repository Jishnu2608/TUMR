// Tells Bing and the other search engines of IndexNow (indexnow.org) which pages the site has, after an
// upload. The key is public by design: the same text lies at the site's address and proves that the
// request comes from its owner. Sends the page addresses of sitemap.xml, nothing else.
const site = "https://www.tumr.workers.dev";
const key = "ecc284ac0970d9356a4590f471d9cf77";

const map = await (await fetch(`${site}/sitemap.xml`)).text();
const urlList = [...map.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
if (urlList.length === 0) throw new Error("no pages in sitemap.xml");
const answer = await fetch("https://api.indexnow.org/indexnow", {
  method: "POST",
  headers: { "Content-Type": "application/json; charset=utf-8" },
  body: JSON.stringify({ host: new URL(site).host, key, keyLocation: `${site}/${key}.txt`, urlList }),
});
console.log(`indexnow: ${urlList.length} pages, answer ${answer.status}`);
if (!answer.ok) process.exit(1);
