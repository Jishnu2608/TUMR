document.getElementById("owner").textContent = "Storage owner: " + (localStorage.getItem("owner") ?? "none");
console.log("shown " + document.querySelector("h1").textContent);
// Stage 6: does another project with the same address see what this one stored?
console.log("visited before: " + (localStorage.getItem("visited") ?? "never"));
localStorage.setItem("visited", "yes");
