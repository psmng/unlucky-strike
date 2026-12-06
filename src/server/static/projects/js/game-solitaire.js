(function () {
  "use strict";
  const board = document.getElementById("solitaire-board");
  const result = document.getElementById("game-result");
  const suits = ["♠","♥","♦","♣"];
  let stock = [], waste = [], foundations = [[],[],[],[]], tableau = [], selected = null, moves = 0;
  let best = Number(localStorage.getItem("arcade-solitaire-best") || 0);
  document.getElementById("solitaire-best").textContent = best || "-";

  function shuffle(cards) {
    for (let i=cards.length-1;i>0;i--) {
      const j=Math.floor(Math.random()*(i+1));
      [cards[i],cards[j]]=[cards[j],cards[i]];
    }
  }
  function restart() {
    const deck=[];
    suits.forEach((suit,suitIndex)=>{
      for(let rank=1;rank<=13;rank++) deck.push({suit,suitIndex,rank,faceUp:false});
    });
    shuffle(deck);
    tableau=Array.from({length:7},()=>[]);
    for(let col=0;col<7;col++) for(let row=0;row<=col;row++) {
      const card=deck.pop();
      card.faceUp=row===col;
      tableau[col].push(card);
    }
    stock=deck; waste=[]; foundations=[[],[],[],[]]; selected=null; moves=0;
    document.getElementById("solitaire-moves").textContent="0";
    result.textContent="";
    render();
  }
  function rankName(rank) { return rank===1?"A":rank===11?"J":rank===12?"Q":rank===13?"K":String(rank); }
  function cardLabel(card) { return rankName(card.rank)+card.suit; }
  function makeCard(card, source, locationIndex, cardIndex) {
    const button=document.createElement("button");
    button.type="button";
    button.className="solitaire-card";
    if (!card.faceUp) button.classList.add("is-hidden");
    else if (card.suitIndex===1 || card.suitIndex===2) button.classList.add("is-red");
    if (selected && selected.source===source && selected.locationIndex===locationIndex && selected.cardIndex===cardIndex)
      button.classList.add("is-selected");
    button.textContent=card.faceUp?cardLabel(card):"";
    button.addEventListener("click",()=>cardClick(source,locationIndex,cardIndex));
    return button;
  }
  function cardClick(source, locationIndex, cardIndex) {
    if (source==="stock") {
      if (stock.length) waste.push({...stock.pop(),faceUp:true});
      else while(waste.length) stock.push({...waste.pop(),faceUp:false});
      selected=null; countMove(); render(); return;
    }
    if (source==="waste") {
      if (!waste.length) return;
      if (!selected) selected={source,locationIndex:0,cardIndex:waste.length-1};
      else tryDestination(source,locationIndex,cardIndex);
      render(); return;
    }
    if (source==="foundation") {
      if (selected) tryDestination(source,locationIndex,cardIndex);
      else if (foundations[locationIndex].length) {
        selected={source,locationIndex,cardIndex:foundations[locationIndex].length-1};
      }
      render(); return;
    }
    if (source==="tableau") {
      const column=tableau[locationIndex];
      if (!cardIndex && cardIndex!==0) cardIndex=column.length-1;
      if (!column.length) {
        if (selected) tryDestination(source,locationIndex,0);
        return render();
      }
      const card=column[cardIndex];
      if (!card.faceUp) {
        if (cardIndex===column.length-1) card.faceUp=true;
        render(); return;
      }
      if (!selected) selected={source,locationIndex,cardIndex};
      else tryDestination(source,locationIndex,cardIndex);
      render();
    }
  }
  function countMove() {
    moves++;
    document.getElementById("solitaire-moves").textContent=moves;
  }
  function tryDestination(destination, locationIndex) {
    const cards=getSelectedCards();
    if (!cards.length) return;
    if (destination==="tableau") {
      const column=tableau[locationIndex];
      const top=column[column.length-1];
      const first=cards[0];
      if ((!top && first.rank===13) || (top && top.faceUp && top.rank===first.rank+1 && top.suitIndex%2!==first.suitIndex%2)) {
        removeSelected();
        cards.forEach(card=>column.push(card));
        selected=null; countMove(); revealTableau(); checkWin();
      }
    } else if (destination==="foundation" && cards.length===1) {
      const pile=foundations[locationIndex];
      const top=pile[pile.length-1];
      if (cards[0].suitIndex===locationIndex && ((!top && cards[0].rank===1) || (top && cards[0].rank===top.rank+1))) {
        removeSelected(); pile.push(cards[0]); selected=null; countMove(); revealTableau(); checkWin();
      }
    }
  }
  function getSelectedCards() {
    if (!selected) return [];
    if (selected.source==="waste") return waste.length?[waste[waste.length-1]]:[];
    if (selected.source==="tableau") return tableau[selected.locationIndex].slice(selected.cardIndex);
    if (selected.source==="foundation") return [foundations[selected.locationIndex][selected.cardIndex]];
    return [];
  }
  function removeSelected() {
    if (selected.source==="waste") waste.pop();
    else if (selected.source==="tableau") tableau[selected.locationIndex].splice(selected.cardIndex);
    else if (selected.source==="foundation") foundations[selected.locationIndex].pop();
  }
  function revealTableau() {
    tableau.forEach(column=>{ if(column.length && !column[column.length-1].faceUp) column[column.length-1].faceUp=true; });
  }
  function checkWin() {
    if (foundations.every(pile=>pile.length===13)) {
      if (!best || moves<best) {
        best=moves; localStorage.setItem("arcade-solitaire-best",best);
        document.getElementById("solitaire-best").textContent=best;
      }
      result.textContent="솔리테어 완성! "+moves+"번 이동";
    }
  }
  function render() {
    board.innerHTML="";
    const top=document.createElement("div"); top.className="solitaire-card";
    top.textContent=stock.length?"뒤집기":"↻";
    top.addEventListener("click",()=>cardClick("stock",-1,-1));
    board.appendChild(top);
    const wasteSlot=document.createElement("div");
    if (waste.length) wasteSlot.appendChild(makeCard(waste[waste.length-1],"waste",0,waste.length-1));
    else wasteSlot.className="solitaire-card";
    board.appendChild(wasteSlot);
    board.appendChild(document.createElement("div"));
    suits.forEach((suit,index)=>{
      const slot=document.createElement("div");
      if(foundations[index].length) slot.appendChild(makeCard(foundations[index][foundations[index].length-1],"foundation",index,foundations[index].length-1));
      else {
        slot.className="solitaire-card";
        slot.textContent=suit;
      }
      slot.addEventListener("click",event=>{
        if(!event.target.classList.contains("solitaire-card") || !foundations[index].length) {
          if(selected) tryDestination("foundation",index);
        }
      });
      board.appendChild(slot);
    });
    while(board.children.length<7) board.appendChild(document.createElement("div"));
    tableau.forEach((column,index)=>{
      const wrapper=document.createElement("div");
      wrapper.style.gridColumn=index+1;
      wrapper.style.gridRow="2";
      column.forEach((card,cardIndex)=>{
        const cardElement=makeCard(card,"tableau",index,cardIndex);
        cardElement.style.display="block";
        cardElement.style.marginBottom="calc(var(--card-peek, 22px) - var(--card-h, 104px))";
        wrapper.appendChild(cardElement);
      });
      if(!column.length) {
        const empty=document.createElement("button");
        empty.type="button"; empty.className="solitaire-card";
        empty.textContent="K";
        empty.addEventListener("click",()=>cardClick("tableau",index,0));
        wrapper.appendChild(empty);
      }
      board.appendChild(wrapper);
    });
  }
  document.getElementById("restart-solitaire").addEventListener("click",restart);
  restart();
})();
