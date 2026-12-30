#version 450
layout(set = 0, binding = 0) uniform sampler2D picture;
layout(push_constant) uniform Numbers {
    vec2 used;
    float scale;
} numbers;
layout(location = 0) in vec2 place;
layout(location = 0) out vec4 chroma;

void main() {
    chroma = vec4(texture(picture, place).br * numbers.scale, 0.0, 1.0);
}
