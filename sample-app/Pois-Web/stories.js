/** The issue. The pictures are free for everybody; README.md says where they come from. */
export const stories = [
  {
    id: "rain",
    title: "Rain, out of focus",
    lead: "A wet window, a street behind it, and a lens that looks at neither.",
    by: "Words by Ines Rahm",
    img: "img/rain.jpg",
    alt: "Out-of-focus lights shine as large round dots behind raindrops on a dark window",
    text: [
      "Turn the ring on an old lens until the street falls apart. The lamps do not get darker. They get rounder. Each point of light opens into a disc, and where two discs meet a third colour appears that was never in the street.",
      "The disc is a picture of the lens itself. What you see is the shape of the opening the light came through: round when it stands wide open, six or eight-sided when the blades close a little. A photograph of a rainy evening is also a portrait of a piece of glass and metal.",
      "Photographers call it bokeh, from a Japanese word for blur. It took a word from another language to say that the part of the picture that is not sharp can be the good part.",
      "Try it without a camera. Hold a finger close to your face, look at the finger, and let the window behind it go. The lights will swell up, one after the other, and stay there as long as you do not look at them.",
    ],
  },
  {
    id: "moon",
    title: "The largest dot in the sky",
    lead: "It looks enormous over the hills. It is not, and that is the lovely part.",
    by: "Words by Tomas Weil",
    img: "img/moon.jpg",
    alt: "A pink full moon stands behind the branches of a Joshua tree at dusk",
    text: [
      "When the moon comes up behind a hill it seems to fill half the valley. An hour later, high up, it has shrunk to a coin. Nothing has happened to it. Hold a pea at arm's length and it covers the moon both times.",
      "People have argued about this for more than two thousand years. The eye measures against what stands next to it, a tree, a ridge, a house, and up there it finds nothing to measure against. That is a good part of the answer, and still not all of it.",
      "Now and then the moon really is a little larger. Its path is not a circle, and when it is full at its nearest point it appears about a seventh wider than at its farthest. Hardly anybody would notice, if nobody told them.",
      "So go out for the wrong reason. Look at the large moon that is not large. It is the oldest full stop we have, and it is hung up again every month.",
    ],
  },
  {
    id: "poppies",
    title: "A field that waited",
    lead: "Poppies can sleep in the ground for decades. All they need is someone who digs.",
    by: "Words by Ines Rahm",
    img: null, // drawn: see field() in dots.js
    alt: "Drawn poppies, red dots that get smaller towards the horizon of a green field",
    text: [
      "One summer there is wheat, the next summer there is wheat, and then a pipe has to be laid. The digger comes, the earth lies open for a week, and in June a red stripe runs across the field, exactly as wide as the trench.",
      "The seeds had been there all along. A poppy drops thousands of them, small as dust, and most end up too deep to begin. They wait. Light tells them that the ground has been turned, and light is what they have been waiting for.",
      "Each flower lasts a day or two. The petals come out of the bud creased like a shirt from a suitcase, smooth themselves in the sun, and are on the ground by the next evening. The field stays red because there is always another one.",
      "From far away you see a colour. Closer, you see dots. Closer still you see that no two of them face the same way.",
    ],
  },
  {
    id: "ladybird",
    title: "Seven is only one answer",
    lead: "Count the spots on a ladybird and you learn its family, not its age.",
    by: "Words by Tomas Weil",
    img: "img/ladybird.jpg",
    alt: "A ladybird sits on a green leaf, seen from close up",
    text: [
      "Every child knows it, and every child is told it by somebody who should know better: one spot for each year. A ladybird that lived seven years would be a very old ladybird. Most see one winter.",
      "The spots belong to the kind. There is one with two, one with seven, one with twenty-two on bright yellow. Some have none at all, and some wear so many that they have run together into a chequered cloth.",
      "They are not there for us. Red with black is a message to birds, and it says: I taste terrible. It is the truth. A frightened ladybird lets a bitter yellow drop out of its knees, and a young bird needs that lesson only once.",
      "So the dots are a warning, and we put them on dresses, cups and umbrellas because they look cheerful. Nobody has ever misread a sign so gladly.",
    ],
  },
  {
    id: "dandelion",
    title: "A clock to blow away",
    lead: "A dandelion is a dot made of dots, and each of them can fly.",
    by: "Words by Ines Rahm",
    img: "img/dandelion.jpg",
    alt: "A dandelion clock stands alone against a deep blue sky",
    text: [
      "First it is yellow and nobody wants it in the lawn. Then it closes for a few days, as if it had to think. When it opens again it is a ball, so light and so exact that people kneel down for it.",
      "Children read the time from it. As many breaths as it takes, so many hours has it struck. The clock is always wrong, and it is the only one that is read with the lungs.",
      "Every seed hangs from a small wheel of about a hundred fine hairs. It is nearly all gaps, and it should fall like a pin. In 2018 researchers found out why it does not: the air that slips through the hairs turns into a ring above them, and that ring holds the seed up. Nobody had seen such a ring before.",
      "Most seeds land a few steps away. Some meet a warm wind and are gone for the afternoon. What stays behind is a bald little head, covered with dots, one for each of those who left.",
    ],
  },
  {
    id: "postcard",
    title: "Greetings from very close",
    lead: "An orange grove, snow on the mountain, and a sky that consists of blue specks.",
    by: "Words by Tomas Weil",
    img: "img/postcard.jpg",
    alt: "An old printed postcard shows an orange grove with a snowy mountain behind it",
    text: [
      "The card came from California and somebody paid a cent for it. It shows ripe oranges and fresh snow in one picture, and it wants the people at home to be a little jealous.",
      "Hold it closer. The green breaks up into blue and yellow, the orange into yellow and red. The printer had only a handful of inks, and none of them was orange. He laid dots of different sizes side by side and left the mixing to the eye.",
      "Cards like this one were printed in America in the thirties and forties on paper with a woven surface, which took more ink and made the colours louder. The photograph underneath was often black and white. Somebody in an office far away decided how blue the sky had been.",
      "Your screen does the same, only with light: red, green and blue points, too small to see. You are looking at a dotted picture of a dotted picture. The oranges do not mind.",
    ],
  },
];

export const quote = "From far away you see a colour. Closer, you see dots.";

/** Minutes to read a story, at a calm 200 words a minute. */
export const minutes = (story) => Math.max(1, Math.round(story.text.join(" ").split(/\s+/).length / 200));

export const after = (id) => stories[(stories.findIndex((s) => s.id === id) + 1) % stories.length];
