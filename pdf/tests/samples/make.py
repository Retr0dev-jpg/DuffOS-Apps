#!/usr/bin/env python3
# Makes the documents beside this file, and beside each a picture of its page as
# another program shows it, with 72 dots per inch: `pdftoppm` of Poppler 24.02, or
# PDFium 159.0.8149 for the pages where Poppler has a way of its own.
#
#     python3 make.py [<names>]
#
# Some come out of programs people write documents with: reportlab 5.0, LibreOffice
# 24.2 and Chrome 159. The others are put together here, one for each thing a page can
# have; they are what the programs above do not use. They are in the repository
# because not every computer that runs the tests has these programs. The documents of
# LibreOffice and Chrome have the time in them, so they are not the same bytes the next
# time. Their letters are those of Liberation and DejaVu, which may be given away.
import math, os, random, struct, subprocess, sys, tempfile, zlib
from io import BytesIO
from PIL import Image, ImageDraw, ImageFilter

here = os.path.dirname(os.path.abspath(__file__))
SIDE = 288
DOCUMENTS = {}


def document(make):
    DOCUMENTS[make.__name__.replace('_', '-')] = make
    return make


# ---------------------------------------------------------------- put together here
class Paper:
    """A document of one page, with a table of its objects."""

    def __init__(self):
        self.objects = [b'', b'', b'']

    def object(self, text):
        self.objects.append(text.encode('latin-1') if isinstance(text, str) else text)
        return f'{len(self.objects)} 0 R'

    def stream(self, entries, data, packed=True):
        data = data.encode('latin-1') if isinstance(data, str) else data
        # What is small stays readable: `damage.rs` changes what is in it.
        if packed and len(data) > 4096:
            data, entries = zlib.compress(data, 9), '/Filter /FlateDecode ' + entries
        head = f'<< {entries} /Length {len(data)} >>\nstream\n'.encode('latin-1')
        return self.object(head + data + b'\nendstream')

    def form(self, entries, data, side=SIDE):
        return self.stream(f'/Type /XObject /Subtype /Form /BBox [0 0 {side} {side}] {entries}', data)

    def picture(self, entries, data, packed=True):
        return self.stream('/Type /XObject /Subtype /Image ' + entries, data, packed)

    def finish(self, content, resources='', page='', size=(SIDE, SIDE), catalog='', together=False):
        contents = self.stream('', content)
        self.objects[0] = f'<< /Type /Catalog /Pages 2 0 R {catalog} >>'.encode('latin-1')
        self.objects[1] = b'<< /Type /Pages /Kids [3 0 R] /Count 1 >>'
        box = '' if '/MediaBox' in page else f'/MediaBox [0 0 {size[0]} {size[1]}]'
        self.objects[2] = (f'<< /Type /Page /Parent 2 0 R {box} /Contents {contents} '
                           f'/Resources << {resources} >> {page} >>').encode('latin-1')
        if together:
            return self.together()
        out, places = b'%PDF-1.7\n', []
        for number, data in enumerate(self.objects, 1):
            places.append(len(out))
            out += b'%d 0 obj\n%s\nendobj\n' % (number, data)
        table = len(out)
        out += b'xref\n0 %d\n0000000000 65535 f \n' % (len(places) + 1)
        out += b''.join(b'%010d 00000 n \n' % place for place in places)
        return out + b'trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n' % (len(places) + 1, table)

    def together(self):
        """As newer programs write it: small objects packed together, and a packed table of where they are."""
        small = [number for number, data in enumerate(self.objects, 1) if not data.endswith(b'endstream')]
        heads, bodies = b'', b''
        for number in small:
            heads += b'%d %d ' % (number, len(bodies))
            bodies += self.objects[number - 1] + b'\n'
        pack, table = len(self.objects) + 1, len(self.objects) + 2
        self.stream(f'/Type /ObjStm /N {len(small)} /First {len(heads)}', heads + bodies)
        out, rows = b'%PDF-1.7\n', [(0, 0, 255)]
        for number, data in enumerate(self.objects, 1):
            if number in small:
                rows.append((2, pack, small.index(number)))
            else:
                rows.append((1, len(out), 0))
                out += b'%d 0 obj\n%s\nendobj\n' % (number, data)
        rows.append((1, len(out), 0))
        rows = [struct.pack('>BHB', *row) for row in rows]
        # Each row as what is added to the one above it.
        added = b''.join(b'\x02' + bytes((a - b) % 256 for a, b in zip(row, above)) for row, above in zip(rows, [bytes(4)] + rows))
        self.stream(f'/Type /XRef /Size {table + 1} /W [1 2 1] /Root 1 0 R /DecodeParms << /Predictor 12 /Columns 4 >>', added)
        return out + b'%d 0 obj\n%s\nendobj\nstartxref\n%d\n%%%%EOF\n' % (table, self.objects[-1], len(out))


RAINBOW = ('<< /FunctionType 3 /Domain [0 1] /Bounds [0.3 0.6] /Encode [0 1 0 1 0 1] /Functions ['
           + ' '.join(f'<< /FunctionType 2 /Domain [0 1] /C0 [{a}] /C1 [{b}] /N 1 >>' for a, b in
                      (('1 0 0', '1 1 0'), ('1 1 0', '0 0.6 0.3'), ('0 0.6 0.3', '0 0.2 1'))) + '] >>')


def cells(count, columns, side, gap):
    for index in range(count):
        yield index, 10 + index % columns * (side + gap), SIDE - 10 - side - index // columns * (side + gap)


@document
def blend_modes():
    paper = Paper()
    modes = ('Normal Multiply Screen Overlay Darken Lighten ColorDodge ColorBurn HardLight SoftLight '
             'Difference Exclusion Hue Saturation Color Luminosity').split()
    states = ' '.join(f'/{mode} << /BM /{mode} >>' for mode in modes)
    red = paper.object(f'<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 60 0] /Function {RAINBOW} >>')
    grey = paper.object('<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 0 60] /Function << /FunctionType 2 '
                        '/Domain [0 1] /C0 [0.1 0.1 0.3] /C1 [1 0.8 0.7] /N 1 >> >>')
    content = ''
    for index, x, y in cells(16, 4, 60, 8):
        content += (f'q 1 0 0 1 {x} {y} cm 0 0 60 60 re W n /Red sh /{modes[index]} gs '
                    f'10 10 40 40 re W n /Grey sh Q\n')
    return paper.finish(content, f'/ExtGState << {states} >> /Shading << /Red {red} /Grey {grey} >>')


@document
def blend_modes_in_groups():
    paper = Paper()
    drawing = '/{} gs 0.9 0.6 0.1 rg 20 20 40 40 re f 0.2 0.5 0.9 rg 10 10 30 30 re f'
    content, forms = '0.7 0.8 0.5 rg 0 0 288 288 re f 0.2 0.3 0.4 rg 0 100 288 60 re f\n', ''
    states = '/Whole << /BM /Normal /ca 1 >> /Half << /ca 0.5 >> /Multiply << /BM /Multiply >> /Hue << /BM /Hue >> /Difference << /BM /Difference >>'
    index = 0
    for isolated in ('true', 'false'):
        for mode in ('Whole', 'Multiply', 'Difference', 'Hue'):
            form = paper.form(f'/Group << /S /Transparency /I {isolated} /CS /DeviceRGB >> /Resources << /ExtGState << {states} >> >>',
                              drawing.format(mode))
            forms += f'/F{index} {form} '
            index += 1
    # The blend modes of a group that is not isolated see through it only if it is laid
    # down as it is; so this has the ones that are half transparent isolated only.
    for index, x, y in cells(12, 4, 60, 8):
        name, state = (index, 'Whole') if index < 8 else (index - 8, 'Half')
        content += f'q 1 0 0 1 {x} {y - 20} cm /{state} gs /F{name} Do Q\n'
    return paper.finish(content, f'/ExtGState << {states} >> /XObject << {forms} >>')


def bits(*fields):
    """Numbers one behind the other, each with so many bits, up to whole bytes."""
    number = count = 0
    for value, width in fields:
        number, count = number << width | value, count + width
    number <<= -count % 8
    return number.to_bytes((count + 7) // 8, 'big')


@document
def gradients():
    paper = Paper()
    calculator = paper.stream('/FunctionType 4 /Domain [0 1 0 1] /Range [0 1 0 1 0 1]',
                              '{ 2 copy mul 3 1 roll 360 mul sin 2 div 0.5 add exch }', False)
    mesh = '/ColorSpace /DeviceRGB /BitsPerCoordinate 16 /BitsPerComponent 8 /Decode [0 80 0 80 0 1 0 1 0 1]'

    def corner(x, y, *colour):
        return [(round(part * 65535 / 80), 16) for part in (x, y)] + [(part, 8) for part in colour]

    def points(*places):
        return [(round(part * 65535 / 80), 16) for place in places for part in place]

    red, green, blue, yellow = (255, 0, 0), (0, 160, 0), (0, 0, 255), (255, 220, 0)
    triangles = b''.join(bits((flag, 8), *corner(x, y, *colour)) for flag, x, y, colour in
                         ((0, 5, 5, red), (0, 75, 10, green), (0, 40, 70, blue), (1, 78, 78, yellow)))
    lattice = b''.join(bits(*corner(x * 35 + 2 + y * 3 % 5, y * 25 + 2, *[red, green, blue, yellow][(x + y * 2) % 4]))
                       for y in range(4) for x in range(3))
    # The curve all around, the first corner at the lower left, upwards first.
    around = [(10, 10), (0, 30), (25, 50), (10, 70), (30, 80), (50, 55), (70, 70), (80, 50), (55, 30), (70, 10), (50, 0), (30, 25)]
    colours = [(part, 8) for colour in (red, green, blue, yellow) for part in colour]
    coons = bits((0, 8), *points(*around), *colours)
    tensor = bits((0, 8), *points(*around, (60, 60), (30, 50), (50, 30), (20, 20)), *colours)
    axial = f'/ShadingType 2 /ColorSpace /DeviceRGB /Function {RAINBOW}'
    radial = f'/ShadingType 3 /ColorSpace /DeviceRGB /Function {RAINBOW}'
    shadings = [
        paper.object(f'<< /ShadingType 1 /ColorSpace /DeviceRGB /Matrix [80 0 0 80 0 0] /Function {calculator} >>'),
        paper.object(f'<< {axial} /Coords [10 10 70 60] /Extend [true true] >>'),
        paper.object(f'<< {axial} /Coords [20 0 60 0] /Background [0.8 0.8 0.8] /BBox [5 5 75 60] >>'),
        paper.object(f'<< {radial} /Coords [40 40 5 40 40 38] >>'),
        paper.object(f'<< {radial} /Coords [25 25 5 55 55 20] /Extend [true true] >>'),
        paper.stream(f'/ShadingType 4 /BitsPerFlag 8 {mesh}', triangles),
        paper.stream(f'/ShadingType 5 /VerticesPerRow 3 {mesh}', lattice),
        paper.stream(f'/ShadingType 6 /BitsPerFlag 8 {mesh}', coons),
        paper.stream(f'/ShadingType 7 /BitsPerFlag 8 {mesh}', tensor),
    ]
    content = ''.join(f'q 1 0 0 1 {x} {y} cm 0 0 80 80 re W n /S{index} sh Q\n' for index, x, y in cells(9, 3, 80, 14))
    return paper.finish(content, '/Shading << ' + ' '.join(f'/S{index} {name}' for index, name in enumerate(shadings)) + ' >>')


@document
def gradients_as_paint():
    paper = Paper()
    font = paper.object('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>')
    along = paper.object('<< /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [20 0 268 0] '
                         f'/Extend [true true] /Function {RAINBOW} >> >>')
    # Paint is where the page is, not where the thing is that has it.
    turned = paper.object('<< /PatternType 2 /Matrix [0.7 0.7 -0.7 0.7 144 0] /Shading << /ShadingType 3 /ColorSpace /DeviceRGB '
                          f'/Coords [60 60 0 60 60 70] /Background [1 0.9 0.8] /Function {RAINBOW} >> >>')
    content = '''/Pattern cs /Pattern CS /Along scn BT /F 60 Tf 20 220 Td (Colours) Tj ET
        /Along SCN 12 w 1 J 30 190 m 130 150 180 230 260 180 c S
        /Turned scn 20 20 120 120 re f
        q 0.5 0 0 0.5 160 20 cm 0 0 m 200 0 l 200 200 l 100 80 l 0 200 l h f Q
        /Along SCN 4 w 165 25 100 100 re S'''
    return paper.finish(content, f'/Font << /F {font} >> /Pattern << /Along {along} /Turned {turned} >>')


@document
def tiles():
    paper = Paper()
    coloured = '/PatternType 1 /PaintType 1 /TilingType 1 /Resources << >>'
    plain = '/PatternType 1 /PaintType 2 /TilingType 1 /Resources << >>'
    dots = '0.9 0.3 0.1 rg 0 0 6 6 re f 0.1 0.4 0.8 rg 6 6 6 6 re f'
    patterns = [
        paper.stream(f'{coloured} /BBox [0 0 12 12] /XStep 12 /YStep 12', dots),
        paper.stream(f'{coloured} /BBox [0 0 12 12] /XStep 17.3 /YStep 14.6', dots),
        paper.stream(f'{coloured} /BBox [0 0 12 12] /XStep 12 /YStep 12 /Matrix [0.8 0.6 -0.6 0.8 3 5]', dots),
        # The tiles lie on one another.
        paper.stream(f'{coloured} /BBox [0 0 30 30] /XStep 15 /YStep 15', '0 0.5 0.3 RG 1 w 1 1 28 28 re S'),
        paper.stream(f'{plain} /BBox [0 0 10 10] /XStep 10 /YStep 10', '5 0 m 10 5 l 5 10 l 0 5 l h f'),
        paper.stream(f'{plain} /BBox [0 0 8 8] /XStep 8 /YStep 8 /Matrix [1 0 0.5 1 0 0]', '1 w 0 0 m 8 8 l S'),
        # Much larger than the thing it paints.
        paper.stream(f'{coloured} /BBox [0 0 1000 1000] /XStep 1000 /YStep 1000',
                     '0.2 0.2 0.6 rg 0 0 1000 1000 re f 1 0.8 0.2 rg ' + ' '.join(
                         f'{x} {y} 10 10 re f' for x in range(0, 290, 20) for y in range(0, 290, 20))),
        paper.stream(f'{coloured} /BBox [0 0 3 3] /XStep 3 /YStep 3', '0 0 0 rg 0 0 1.5 1.5 re f'),
        paper.stream(f'{coloured} /BBox [-5 -5 25 5] /XStep -30 /YStep 10', '0.6 0 0.6 rg -5 -5 m 25 0 l -5 5 l f'),
    ]
    content = '/Plain cs ' + ' '.join(
        f'q {"/Pattern cs" if index not in (4, 5) else ("0.8 0 0" if index == 4 else "0 0 0.8")} /P{index} scn {x} {y} 80 80 re f Q\n'
        for index, x, y in cells(9, 3, 80, 14))
    names = ' '.join(f'/P{index} {name}' for index, name in enumerate(patterns))
    return paper.finish(content, f'/ColorSpace << /Plain [/Pattern /DeviceRGB] >> /Pattern << {names} >>')


@document
def masks():
    paper = Paper()
    fade = paper.object('<< /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 288 0] /Function '
                        '<< /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >> >>')
    group = '/Group << /S /Transparency /CS /DeviceGray >>'
    fading = paper.form(f'{group} /Resources << /Shading << /S {fade} >> >>', '/S sh')
    circle = paper.form(group, '1 g 144 144 100 100 re f 0.5 g 60 60 60 60 re f')
    upside_down = paper.stream('/FunctionType 4 /Domain [0 1] /Range [0 1]', '{ 1 exch sub }', False)
    states = {
        'Fade': f'/S /Luminosity /G {fading}',
        'Turned': f'/S /Luminosity /G {fading} /TR {upside_down}',
        'Shape': f'/S /Alpha /G {circle}',
        'Behind': f'/S /Luminosity /G {circle} /BC [0.7]',
    }
    states = ' '.join(f'/{name} << /SMask << /Type /Mask {entries} >> >>' for name, entries in states.items())
    whole = paper.form('/Group << /S /Transparency >>', '0 0.5 0 rg 20 20 248 50 re f 0.8 0 0 rg 20 45 248 50 re f')
    content = f'''0.9 0.9 0.6 rg 0 0 144 288 re f
        q /Fade gs 0 0 0.8 rg 20 220 248 50 re f Q
        q /Turned gs 0.8 0 0.4 rg 20 160 248 50 re f Q
        q /Shape gs 0 0.6 0.6 rg 100 100 188 188 re f Q
        q /Behind gs /Whole Do Q
        q /Fade gs /None gs 0 g 5 5 10 10 re f Q'''
    return paper.finish(content, f'/ExtGState << {states} /None << /SMask /None >> >> /XObject << /Whole {whole} >>')


@document
def colours():
    paper = Paper()
    grey_to_ink = '<< /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.8 0.9 0.1] /N 1 >>'
    two = paper.stream('/FunctionType 4 /Domain [0 1 0 1] /Range [0 1 0 1 0 1]', '{ 1 exch sub exch 1 exch sub dup 3 1 roll 0.5 }', False)
    table = '<' + ''.join('%02x%02x%02x' % (n * 31 & 255, 255 - n * 60, n * 80 & 255) for n in range(4)) + '>'
    profile = paper.stream('/N 3 /Alternate /DeviceRGB', bytes(200))
    four = paper.stream('/N 4 /Alternate /DeviceCMYK', bytes(200))
    spaces = {
        'Rgb': '[/CalRGB << /WhitePoint [0.9505 1 1.089] /Gamma [2.2 2.2 2.2] >>]',
        'Grey': '[/CalGray << /WhitePoint [0.9505 1 1.089] /Gamma 2.2 >>]',
        'Lab': '[/Lab << /WhitePoint [0.9642 1 0.8249] /Range [-100 100 -100 100] >>]',
        'Icc': f'[/ICCBased {profile}]',
        'Icc4': f'[/ICCBased {four}]',
        'Spot': f'[/Separation /Orange /DeviceCMYK {grey_to_ink}]',
        'Two': f'[/DeviceN [/One /Other] /DeviceRGB {two}]',
        'Table': f'[/Indexed /DeviceRGB 3 {table}]',
        'None': f'[/Separation /None /DeviceCMYK {grey_to_ink}]',
    }
    fields = []
    for ink in range(4):
        for strength in (1, 0.6, 0.3):
            fields.append(' '.join(str(strength if ink == other else 0) for other in range(4)) + ' k')
    fields += ['1 1 0 0 k', '0 1 1 0 k', '1 0 1 0 k', '1 1 1 0 k', '0.2 0.4 0.6 0.3 k', '0.5 g']
    fields += [f'/Lab cs {values} sc' for values in ('50 0 0', '60 80 0', '60 -80 40', '40 20 -90', '90 0 80', '100 0 0')]
    fields += ['/Rgb cs 0.8 0.4 0.1 sc', '/Grey cs 0.5 sc', '/Icc cs 0.1 0.7 0.4 sc', '/Icc4 cs 0.5 0 0.5 0.1 sc',
               '/Spot cs 1 sc', '/Spot cs 0.5 sc', '/Two cs 0.9 0.1 sc', '/Two cs 0.2 0.8 sc',
               '/Table cs 1 sc', '/Table cs 2 sc', '/Table cs 3 sc', '/None cs 1 sc']
    content = ''.join(f'q {fields[index]} {x} {y} 38 38 re f Q\n' for index, x, y in cells(len(fields), 6, 38, 8))
    return paper.finish(content, '/ColorSpace << ' + ' '.join(f'/{name} {space}' for name, space in spaces.items()) + ' >>')


@document
def groups():
    paper = Paper()
    inner = paper.form('/Group << /S /Transparency >>', '0 0.6 0 rg 0 0 60 60 re f 0 0 0.8 rg 30 30 60 60 re f', 100)
    outer = paper.form(f'/Group << /S /Transparency >> /Resources << /XObject << /Inner {inner} >> '
                       '/ExtGState << /Half << /ca 0.5 >> >> >>',
                       '0.9 0.2 0.1 rg 10 40 80 20 re f /Half gs /Inner Do', 100)
    loose = paper.form('', '0 0.6 0 rg 0 0 60 60 re f 0 0 0.8 rg 30 30 60 60 re f', 100)
    bent = paper.form('/Matrix [0.8 0.3 -0.3 0.8 40 10]', '0.2 0.2 0.2 rg -50 -50 300 300 re f', 100)
    content = '''0.8 0.9 1 rg 0 130 288 30 re f 0 0 288 30 re f
        q 1 0 0 1 10 170 cm /Half gs /Loose Do Q
        q 1 0 0 1 150 170 cm /Half gs /Inner Do Q
        q 1 0 0 1 10 50 cm /Half gs /Outer Do Q
        q 160 90 m 260 40 l 260 140 l h W n 1 0 0 1 160 40 cm /Half gs /Inner Do Q
        q 1 0 0 1 180 0 cm 0.5 0 0 0.5 0 0 cm /Bent Do Q'''
    return paper.finish(content, f'/ExtGState << /Half << /ca 0.5 /CA 0.5 >> >> /XObject << /Inner {inner} /Outer {outer} /Loose {loose} /Bent {bent} >>')


@document
def lines():
    paper = Paper()
    content = '0 G\n'
    for index in range(9):
        y = 278 - index * 12
        content += f'{index % 3} J {index % 3} j {(index + 1) * 0.8} w 15 {y} m 70 {y} l 80 {y - 8} l 90 {y} l S\n'
    dashes = ['[4]', '[8 4]', '[1 3 6]', '[0 6]', '[10 3 2 3]', '[3 0]', '[0.01 0.01]', '[20 5]', '[0]']
    for index, dash in enumerate(dashes):
        y = 278 - index * 12
        content += f'{index % 2} J 3 w {dash} {index} d 110 {y} m 270 {y} l S\n'
    content += '''[] 0 d 0 J 0 j 0.1 w 15 150 m 270 160 l S 0 w 15 140 m 270 150 l S
        q 1 0 0 0.1 0 0 cm 10 w 20 1000 m 100 1000 l 100 1300 l S Q
        q 0.7 0.7 -0.7 0.7 180 90 cm 0 0 1 RG 8 w 10 M 0 0 40 40 re S Q
        1 0 0 RG 5 w 4 M 220 100 m 260 105 l 220 110 l S 20 M 220 120 m 260 125 l 220 130 l S
        0 0.5 0 RG 1 J 12 w 30 60 m 30 60 l S 60 60 m h S 0 J 90 60 m 90 60 l S 2 J 120 60 m 120 60 l S
        1 w 0 g 150 40 100 0 re f 150 30 100 0.2 re f 150 25 100 0.5 re f 150 20 0.3 -15 re f 160 20 0.6 -15 re f
        0 0 0.7 rg 20 10 m 60 10 l 60 40 l 20 40 l h 30 15 m 50 15 l 50 35 l 30 35 l h f*
        70 10 m 110 10 l 110 40 l 70 40 l h 80 15 m 100 15 l 100 35 l 80 35 l h f'''
    return paper.finish(content)


@document
def text_modes():
    paper = Paper()
    fonts = {'H': 'Helvetica', 'T': 'Times-Bold', 'C': 'Courier', 'S': 'Symbol', 'Z': 'ZapfDingbats'}
    names = ' '.join(f'/{key} ' + paper.object(f'<< /Type /Font /Subtype /Type1 /BaseFont /{name} >>') for key, name in fonts.items())
    fade = paper.object(f'<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 288 0] /Function {RAINBOW} >>')
    content = '''0.8 0.1 0.1 rg 0 0 0.6 RG BT /T 36 Tf 10 250 Td (Fill) Tj 1 Tr (Line) Tj 2 Tr 1.5 w (Both) Tj 3 Tr (No) Tj ET
        q BT /T 60 Tf 7 Tr 10 190 Td (Clip me) Tj ET /Fade sh Q
        BT 0 g 0 Tr /H 10 Tf 10 170 Td (Plain) Tj 3 Tc ( wide letters) Tj 0 Tc 12 Tw ( wide words here) Tj ET
        BT 0 Tw 0 Tc 150 Tz 10 155 Td (Stretched) Tj 60 Tz ( pressed together) Tj 100 Tz 5 Ts ( up) Tj -5 Ts ( down) Tj 0 Ts ET
        BT 14 TL 10 135 Td (One) Tj T* (Two) Tj (Three) ' 2 1 (Four) " [(A) 120 (W) 120 (A) 95 (Y again)] TJ ET
        BT /S 14 Tf 120 135 Td (abgdp \\245 \\345) Tj /Z 14 Tf 0 -18 Td (!4Hlnqu) Tj /C 9 Tf 0 -18 Td (fixed 0123) Tj ET
        BT /H 12 Tf 0.87 0.5 -0.5 0.87 200 60 Tm (Turned) Tj 1 0 0.4 1 10 40 Tm (Slanted) Tj -1 0 0 1 120 40 Tm (Mirrored) Tj ET
        BT /H 5 Tf 10 20 Td (Small print is read as well as it can be, with the distances between the letters as they are meant.) Tj
        /H 3 Tf 0 -8 Td (And this is what is left of it when there are three points only, in a line across the page.) Tj ET
        BT /H 140 Tf 210 90 Td (g) Tj ET'''
    return paper.finish(content, f'/Font << {names} >> /Shading << /Fade {fade} >>')


@document
def drawn_letters():
    paper = Paper()
    bitmap = 'q 600 0 0 700 0 0 cm BI /W 6 /H 7 /IM true /BPC 1 /D [1 0] ID \x78\x84\x80\x9c\x84\x84\x78 EI Q'
    shapes = {
        'a': '700 0 0 0 600 700 d1 0 0 600 700 re f',
        'b': '700 0 0 0 600 700 d1 ' + bitmap,
        'c': '700 0 d0 1 0 0 rg 0 0 300 700 re f 0 0.6 0 rg 300 0 300 700 re f',
        'd': '700 0 0 0 600 700 d1 60 w 50 50 500 600 re S /F 700 Tf',
    }
    procedures = ' '.join(f'/{name} {paper.stream("", shape)}' for name, shape in shapes.items())
    font = paper.object('<< /Type /Font /Subtype /Type3 /FontBBox [0 0 700 700] /FontMatrix [0.001 0 0 0.001 0 0] /FirstChar 97 '
                        f'/LastChar 100 /Widths [700 700 700 700] /Encoding << /Differences [97 /a /b /c /d] >> /Resources << >> /CharProcs << {procedures} >> >>')
    content = '''0 0 0.7 rg BT /F 40 Tf 10 230 Td (abcd) Tj 0 -60 Td /F 20 Tf (abcdabcd) Tj 0 -30 Td /F 9 Tf (bbbbbbbbbbbbbbbbbbbbbbbb) Tj
        0 -20 Td /F 6 Tf (abcdbbbbbbbbbbbbbbbbbbbbbbbb) Tj ET
        q /Half gs BT /F 40 Tf 0.9 0.3 -0.3 0.9 60 30 Tm (abcd) Tj ET Q'''
    return paper.finish(content, f'/Font << /F {font} >> /ExtGState << /Half << /ca 0.4 >> >>')


# ---------------------------------------------------------------- pictures in it
def photograph(width, height, mode='RGB'):
    """Something with soft and sharp places in it."""
    image = Image.new('RGB', (width, height))
    image.putdata([(int(255 * x / width), int(255 * y / height), int(127 + 127 * math.sin(x / 9 + y / 14)))
                   for y in range(height) for x in range(width)])
    draw = ImageDraw.Draw(image)
    draw.ellipse((width * 0.2, height * 0.2, width * 0.6, height * 0.7), fill=(250, 240, 200), outline=(0, 0, 0), width=2)
    draw.line((0, height, width, 0), fill=(255, 255, 255), width=3)
    return image.convert(mode)


def scan(width, height):
    """A page out of a scanner: 0 is black."""
    image = Image.new('L', (width, height), 255)
    draw = ImageDraw.Draw(image)
    for row in range(6):
        draw.text((width * 0.05, height * (0.05 + row * 0.15)), 'Scanned words 0123', fill=0, font_size=height * 0.11)
    draw.rectangle((2, 2, width - 3, height - 3), outline=0, width=2)
    return image.point(lambda value: 255 * (value > 127)).convert('1')


def saved(image, kind, **options):
    out = BytesIO()
    image.save(out, kind, **options)
    return out.getvalue()


def fax(image, kind):
    data = saved(image, 'TIFF', compression=kind, strip_size=1 << 30)
    with Image.open(BytesIO(data)) as tiff:
        places, lengths = tiff.tag_v2[273], tiff.tag_v2[279]
    assert len(places) == 1, 'more than one strip'
    return data[places[0]:places[0] + lengths[0]]


def lzw(data):
    """Clears its table as soon as it is full."""
    out, table, width, word = [(256, 9)], {bytes([n]): n for n in range(256)}, 9, b''
    count = 258
    for byte in data:
        longer = word + bytes([byte])
        if longer in table:
            word = longer
            continue
        out.append((table[word], width))
        table[longer] = count
        count += 1
        if count + 1 > 1 << width and width < 12:
            width += 1
        if count >= 4094:
            out.append((256, width))
            table, width, count = {bytes([n]): n for n in range(256)}, 9, 258
        word = bytes([byte])
    return bits(*out, (table[word], width), (257, width))


def runs(data):
    out = b''
    while data:
        same = next((n for n, byte in enumerate(data[:128]) if byte != data[0]), min(len(data), 128))
        if same > 1:
            out, data = out + bytes([257 - same, data[0]]), data[same:]
        else:
            out, data = out + bytes([0, data[0]]), data[1:]
    return out + b'\x80'


def base85(data):
    out = ''
    for at in range(0, len(data), 4):
        part = data[at:at + 4]
        value, letters = int.from_bytes(part.ljust(4, b'\0'), 'big'), ''
        for _ in range(5):
            value, letters = value // 85, chr(33 + value % 85) + letters
        out += 'z' if letters == '!!!!!' and len(part) == 4 else letters[:len(part) + 1]
    return (out + '~>').encode()


def jbig2(image):
    """One region of the whole page, packed as a fax is."""
    width, height = image.size
    data = fax(image, 'group4')
    region = struct.pack('>IIIIB', width, height, 0, 0, 0) + b'\x01' + data
    page = struct.pack('>IIIIBH', width, height, 0, 0, 0, 0)
    return (struct.pack('>IBBBI', 0, 48, 0, 1, len(page)) + page
            + struct.pack('>IBBBI', 1, 38, 0, 1, len(region)) + region)


@document
def packed_pictures():
    paper = Paper()
    photo, page = photograph(64, 48), scan(256, 160)
    colour = '/Width 64 /Height 48 /BitsPerComponent 8 /ColorSpace /DeviceRGB'
    black = '/Width 256 /Height 160 /BitsPerComponent 1 /ColorSpace /DeviceGray'
    differences = b''.join(b'\x01' + bytes((raw[at] - (raw[at - 3] if at >= 3 else 0)) & 255 for at in range(len(raw)))
                           for raw in (photo.crop((0, y, 64, y + 1)).tobytes() for y in range(48)))
    pictures = [
        paper.picture(f'{colour} /Filter /DCTDecode', saved(photo, 'JPEG', quality=90), False),
        paper.picture(f'{colour} /Filter /JPXDecode', saved(photo, 'JPEG2000', quality_mode='rates', quality_layers=[8]), False),
        paper.picture(f'{colour} /Filter /LZWDecode', lzw(photo.tobytes()), False),
        paper.picture(f'{colour} /Filter [/ASCII85Decode /RunLengthDecode]', base85(runs(photo.tobytes())), False),
        paper.picture(f'{colour} /DecodeParms << /Predictor 15 /Colors 3 /Columns 64 >>', differences),
        paper.picture(f'{colour.replace("RGB", "CMYK")} /Filter /DCTDecode /Decode [1 0 1 0 1 0 1 0]',
                      saved(photograph(64, 48, 'CMYK'), 'JPEG', quality=90), False),
        paper.picture(f'{black} /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 256 /Rows 160 >>', fax(page, 'group4'), False),
        paper.picture(f'{black} /Filter /CCITTFaxDecode /DecodeParms << /K 0 /Columns 256 /Rows 160 /EndOfLine true >>', fax(page, 'group3'), False),
        paper.picture(f'{black} /Filter /JBIG2Decode', jbig2(page), False),
    ]
    content = ''.join(f'q 80 0 0 60 {x} {y + 10} cm /P{index} Do Q\n' for index, x, y in cells(9, 3, 80, 14))
    return paper.finish(content, '/XObject << ' + ' '.join(f'/P{index} {name}' for index, name in enumerate(pictures)) + ' >>')


@document
def kinds_of_pictures():
    paper = Paper()
    grid = [(x, y) for y in range(16) for x in range(16)]
    size = '/Width 16 /Height 16'
    table = '[/Indexed /DeviceRGB 15 <' + ''.join('%02x%02x%02x' % (n * 17, 255 - n * 17, n * 40 & 255) for n in range(16)) + '>]'
    few = bits(*(((x ^ y) & 15, 4) for x, y in grid))
    rgb = bytes(part for x, y in grid for part in (x * 17, y * 17, 128))
    soft = paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceGray', bytes(min(x * y * 3, 255) for x, y in grid))
    fine = paper.picture('/Width 64 /Height 64 /BitsPerComponent 1 /ColorSpace /DeviceGray',
                         bits(*(((x - 32) ** 2 + (y - 32) ** 2 < 900, 1) for y in range(64) for x in range(64))))
    hard = paper.picture('/Width 8 /Height 8 /BitsPerComponent 1 /ImageMask true', bits(*(((x + y) % 2, 1) for y in range(8) for x in range(8))))
    pictures = [
        paper.picture(f'{size} /BitsPerComponent 1 /ColorSpace /DeviceGray', bits(*(((x + y) // 3 % 2, 1) for x, y in grid))),
        paper.picture(f'{size} /BitsPerComponent 2 /ColorSpace /DeviceGray', bits(*((x // 4, 2) for x, y in grid))),
        paper.picture(f'{size} /BitsPerComponent 4 /ColorSpace {table}', few),
        paper.picture(f'{size} /BitsPerComponent 16 /ColorSpace /DeviceRGB', b''.join(struct.pack('>HHH', x * 4000, 60000, y * 4000) for x, y in grid)),
        paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB /Decode [1 0 0 1 0 0.5]', rgb),
        paper.picture(f'{size} /BitsPerComponent 4 /ColorSpace {table} /Mask [3 6]', few),
        paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB /SMask {soft}', rgb),
        paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB /SMask {fine}', rgb),
        paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB /Mask {hard}', rgb),
        paper.picture(f'{size} /BitsPerComponent 1 /ImageMask true', bits(*((x * y // 9 % 2, 1) for x, y in grid))),
        paper.picture(f'{size} /BitsPerComponent 1 /ImageMask true /Decode [1 0] /Interpolate true', bits(*((x * y // 9 % 2, 1) for x, y in grid))),
        paper.picture(f'{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB /Interpolate true', rgb),
    ]
    content = '0.6 0.9 0.6 rg 0 0 288 140 re f 0.7 0 0.5 rg\n'
    content += ''.join(f'q 56 0 0 56 {x} {y} cm /P{index} Do Q\n' for index, x, y in cells(12, 4, 56, 14))
    content += '''q 50 0 0 50 10 10 cm BI /W 4 /H 4 /BPC 8 /CS /G /F /AHx ID 00 40 80 C0 40 80 C0 FF 80 C0 FF C0 C0 FF C0 80 > EI Q
        q 0 50 -50 0 130 10 cm /P3 Do Q q -50 0 0 -50 195 60 cm /P3 Do Q q 35 35 -35 35 240 5 cm /P3 Do Q'''
    return paper.finish(content, '/XObject << ' + ' '.join(f'/P{index} {name}' for index, name in enumerate(pictures)) + ' >>')


@document
def pictures_in_other_sizes():
    paper = Paper()
    photo, page = photograph(600, 400), scan(1200, 700)
    # What is behind the part that shines through is black in many files.
    logo = Image.new('RGB', (400, 400))
    ImageDraw.Draw(logo).ellipse((40, 40, 360, 360), fill=(230, 60, 20))
    cover = Image.new('L', (400, 400))
    ImageDraw.Draw(cover).ellipse((40, 40, 360, 360), fill=255)
    cover = paper.picture('/Width 400 /Height 400 /BitsPerComponent 8 /ColorSpace /DeviceGray', cover.tobytes())
    names = {
        'Photo': paper.picture('/Width 600 /Height 400 /BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /DCTDecode', saved(photo, 'JPEG', quality=85), False),
        'Scan': paper.picture('/Width 1200 /Height 700 /BitsPerComponent 1 /ColorSpace /DeviceGray /Filter /CCITTFaxDecode '
                              '/DecodeParms << /K -1 /Columns 1200 >>', fax(page, 'group4'), False),
        'Stencil': paper.picture('/Width 1200 /Height 700 /BitsPerComponent 1 /ImageMask true /Filter /CCITTFaxDecode '
                                 '/DecodeParms << /K -1 /Columns 1200 >>', fax(page, 'group4'), False),
        'Logo': paper.picture(f'/Width 400 /Height 400 /BitsPerComponent 8 /ColorSpace /DeviceRGB /SMask {cover}', logo.tobytes()),
    }
    content = '''q 130.5 0 0 87.3 10.2 190.7 cm /Photo Do Q q 130 0 0 76 150 195 cm /Scan Do Q
        q 60 0 0 40 10 140 cm /Photo Do Q q 20 0 0 13 80 150 cm /Photo Do Q q 3 0 0 2 110 150 cm /Photo Do Q
        0 0.3 0.7 rg q 130 0 0 76 150 110 cm /Stencil Do Q
        q 90 40 -30 70 40 10 cm /Photo Do Q q 60 -30 40 80 170 40 cm /Scan Do Q
        q 40 0 0 40 130 60 cm /Logo Do Q q 25 10 -10 25 260 60 cm /Logo Do Q
        q 40 0 0 -20 130 40 cm /Photo Do Q q 5000 0 0 5000 -2500 -4970 cm 0.5 0.5 0.505 0.505 re W n /Photo Do Q'''
    return paper.finish(content, '/XObject << ' + ' '.join(f'/{name} {picture}' for name, picture in names.items()) + ' >>')


@document
def turned_page():
    paper = Paper()
    font = paper.object('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>')
    dots = paper.stream('/PatternType 1 /PaintType 1 /TilingType 1 /Resources << >> /BBox [0 0 10 10] /XStep 10 /YStep 10',
                        '0.9 0.3 0.1 rg 0 0 4 9 re f')
    note = paper.stream('/Type /XObject /Subtype /Form /BBox [0 0 100 40]', '1 1 0.6 rg 0 0 100 40 re f 0 G 0.5 0.5 99 39 re S 0 g 10 10 20 20 re f')
    notes = (f'/Annots [<< /Type /Annot /Subtype /Stamp /Rect [150 150 250 200] /AP << /N {note} >> >> '
             f'<< /Type /Annot /Subtype /Stamp /Rect [150 250 200 280] /F 2 /AP << /N {note} >> >>]')
    content = '''0.9 0.95 1 rg 0 0 400 400 re f 0 g BT /F 20 Tf 60 300 Td (This page is) Tj 0 -24 Td (on its side) Tj ET
        /Pattern cs /Dots scn 60 100 80 80 re f 1 0 0 RG 2 w 51 51 198 298 re S'''
    return paper.finish(content, f'/Font << /F {font} >> /Pattern << /Dots {dots} >>',
                        f'/MediaBox [0 0 400 400] /CropBox [50 50 250 350] /Rotate 90 {notes}')


@document
def layers():
    paper = Paper()
    on, off = (paper.object(f'<< /Type /OCG /Name ({name}) >>') for name in ('Shown', 'Not shown'))
    either = paper.object(f'<< /Type /OCMD /OCGs [{on} {off}] /P /AllOn >>')
    hidden = paper.form(f'/OC {off}', '1 0 0 rg 0 0 100 100 re f', 100)
    shown = paper.form(f'/OC {on}', '0 0.6 0.2 rg 0 0 100 100 re f', 100)
    content = '''/OC /On BDC 0 0 0.8 rg 20 200 60 60 re f EMC /OC /Off BDC 1 0 0 rg 100 200 60 60 re f
        /Span << >> BDC 110 210 60 60 re f EMC 0 1 0 rg 120 220 60 60 re f EMC 200 200 60 60 re f
        /OC /Both BDC 1 0 0 rg 0 100 288 50 re f EMC q 0.5 0 0 0.5 20 20 cm /Hidden Do Q q 0.5 0 0 0.5 100 20 cm /Shown Do Q'''
    return paper.finish(content, f'/Properties << /On {on} /Off {off} /Both {either} >> /XObject << /Hidden {hidden} /Shown {shown} >>',
                        catalog=f'/OCProperties << /OCGs [{on} {off}] /D << /OFF [{off}] >> >>')


@document
def objects_packed_together():
    paper = Paper()
    font = paper.object('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>')
    fade = paper.object(f'<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [20 0 268 0] /Function {RAINBOW} /Extend [true true] >>')
    content = '''BT /F 18 Tf 20 240 Td (All its small objects) Tj 0 -24 Td (are in one packed one.) Tj ET
        q 20 60 248 120 re W n /Fade sh Q'''
    return paper.finish(content, f'/Font << /F {font} >> /Shading << /Fade {fade} >>', together=True)


@document
def downwards():
    from reportlab.pdfbase.ttfonts import TTFontFile
    words = 'Down wards'
    letters = sorted(set(words))
    font = TTFontFile('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf')
    # The letters of the small font are numbered from 1, in the order they are asked for.
    few = font.makeSubset([ord(letter) for letter in letters])
    glyphs = [letters.index(letter) + 1 for letter in words]
    widths = '1 [' + ' '.join(str(round(font.charWidths[ord(letter)])) for letter in letters) + ']'
    paper = Paper()
    program = paper.stream(f'/Length1 {len(few)}', few)
    about = paper.object(f'<< /Type /FontDescriptor /FontName /AAAAAA+DejaVuSans /Flags 4 /FontBBox [-200 -300 1300 1000] /ItalicAngle 0 /Ascent 900 '
                         f'/Descent -200 /CapHeight 700 /StemV 80 /FontFile2 {program} >>')
    kinds = {}
    for name, more in (('Plain', ''), ('Close', '/DW2 [880 -700]'), ('Other', f'/W2 [{glyphs[0]} [-2000 0 800]]')):
        inner = paper.object('<< /Type /Font /Subtype /CIDFontType2 /BaseFont /AAAAAA+DejaVuSans /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) '
                             f'/Supplement 0 >> /FontDescriptor {about} /DW 600 /W [{widths}] {more} >>')
        for way in 'HV':
            kinds[name + way] = paper.object('<< /Type /Font /Subtype /Type0 /BaseFont /AAAAAA+DejaVuSans /Encoding '
                                             f'/Identity-{way} /DescendantFonts [{inner}] >>')
    text = '<' + ''.join(f'{glyph:04x}' for glyph in glyphs) + '>'
    content = f'''BT /PlainH 24 Tf 20 255 Td {text} Tj /PlainV 20 Tf 20 -20 Td {text} Tj /CloseV 20 Tf 40 0 Td {text} Tj
        /OtherV 14 Tf 40 0 Td {text} Tj 2 Tc 40 0 Td 20 Tw {text} Tj 0.7 0.7 -0.7 0.7 230 200 Tm 0 Tc {text} Tj ET'''
    return paper.finish(content, '/Font << ' + ' '.join(f'/{name} {font}' for name, font in kinds.items()) + ' >>')


def secret(data, key):
    """How a Type 1 font hides what is in it, from everybody who has not read how."""
    out = bytearray()
    for byte in data:
        out.append(byte ^ key >> 8)
        key = (out[-1] + key) * 52845 + 22719 & 0xFFFF
    return bytes(out)


def charstring(text):
    """The steps of a letter of a Type 1 font: numbers and the names of what to do with them."""
    steps = {'hstem': [1], 'vstem': [3], 'vmoveto': [4], 'rlineto': [5], 'hlineto': [6], 'vlineto': [7], 'rrcurveto': [8], 'closepath': [9], 'callsubr': [10],
             'return': [11], 'hsbw': [13], 'endchar': [14], 'rmoveto': [21], 'hmoveto': [22], 'vhcurveto': [30], 'hvcurveto': [31], 'seac': [12, 6], 'div': [12, 12]}
    out = bytearray()
    for word in text.split():
        if word in steps:
            out += bytes(steps[word])
        elif -107 <= int(word) <= 107:
            out.append(int(word) + 139)
        elif 108 <= abs(int(word)) <= 1131:
            high, low = divmod(abs(int(word)) - 108, 256)
            out += bytes([high + (247 if int(word) > 0 else 251), low])
        else:
            out += b'\xff' + int(word).to_bytes(4, 'big', signed=True)
    return secret(bytes(4) + bytes(out), 4330)


def type_1():
    """A Type 1 font of a few letters, and how long its three parts are."""
    letters = {
        '.notdef': '0 500 hsbw endchar',
        # Two legs and a bar with a hole; a bowl out of curves; a part that is used twice.
        'a': '50 700 hsbw 0 20 hstem 0 100 vstem 600 vlineto 500 hlineto -600 vlineto -100 hlineto 250 vlineto -300 hlineto -250 vlineto closepath '
             '100 350 rmoveto 300 hlineto 150 vlineto -300 hlineto closepath endchar',
        'e': '50 600 hsbw 250 vmoveto 140 110 110 140 vhcurveto 138 0 112 -112 0 -138 rrcurveto -400 hlineto 0 -90 70 -60 80 0 rrcurveto '
             '200 hlineto -100 vlineto -250 hlineto -140 0 -110 110 0 240 rrcurveto closepath endchar',
        'i': '50 200 hsbw 0 callsubr 0 550 rmoveto 0 callsubr endchar',
        'acute': '100 400 hsbw 650 vmoveto 150 150 rlineto 100 hlineto -150 -150 rlineto closepath endchar',
        'eacute': '50 600 hsbw 100 150 0 101 194 seac',
        'half': '1000 2 div 1000 hsbw 2000 4 div hlineto 300 vlineto -500 hlineto closepath endchar',
    }
    encoding = {97: 'a', 101: 'e', 105: 'i', 104: 'half', 233: 'eacute', 194: 'acute'}
    clear = ('%!PS-AdobeFont-1.0: ByHand 001.000\n11 dict begin\n/FontName /ByHand def\n/PaintType 0 def\n/FontType 1 def\n'
             '/FontMatrix [0.001 0 0 0.001 0 0] readonly def\n/Encoding 256 array\n0 1 255 {1 index exch /.notdef put} for\n'
             + ''.join(f'dup {code} /{name} put\n' for code, name in encoding.items())
             + 'readonly def\n/FontBBox {0 0 1000 1000} readonly def\ncurrentdict end\ncurrentfile eexec\n').encode()
    part = charstring('100 hlineto 150 vlineto -100 hlineto closepath return')
    hidden = (b'dup /Private 8 dict dup begin\n/RD {string currentfile exch readstring pop} executeonly def\n/ND {noaccess def} executeonly def\n'
              b'/NP {noaccess put} executeonly def\n/BlueValues [] def\n/MinFeature {16 16} def\n/password 5839 def\n/lenIV 4 def\n'
              b'/Subrs 1 array\ndup 0 %d RD %s NP\nND\n2 index /CharStrings %d dict dup begin\n' % (len(part), part, len(letters)))
    for name, text in letters.items():
        steps = charstring(text)
        hidden += b'/%s %d RD %s ND\n' % (name.encode(), len(steps), steps)
    hidden += b'end\nend\nreadonly put\nnoaccess put\ndup /FontName get exch definefont pop\nmark currentfile closefile\n'
    hidden = secret(b'hide' + hidden, 55665)
    end = b'0' * 512 + b'\ncleartomark\n'
    return clear + hidden + end, (len(clear), len(hidden), len(end))


@document
def fonts_inside():
    paper = Paper()
    program, lengths = type_1()
    first = paper.stream('/Length1 %d /Length2 %d /Length3 %d' % lengths, program)
    # One of the fonts that are part of the PDF Viewer is as good as any other one here.
    with open(os.path.join(here, '../../font/assets/FoxitSerif.pfb'), 'rb') as file:
        second = paper.stream('/Subtype /Type1C', file.read())
    about = '/Type /FontDescriptor /FontBBox [0 -300 1000 1000] /ItalicAngle 0 /Ascent 900 /Descent -200 /CapHeight 700 /StemV 80'
    fonts = {
        'One': f'/Subtype /Type1 /BaseFont /ByHand /FirstChar 97 /LastChar 105 /Widths [700 0 0 0 600 0 0 1000 200] '
               f'/FontDescriptor {paper.object(f"<< {about} /FontName /ByHand /Flags 4 /FontFile {first} >>")}',
        'Named': f'/Subtype /Type1 /BaseFont /ByHand /FirstChar 65 /LastChar 67 /Widths [700 600 600] /Encoding << /Differences [65 /a /e /eacute] >> '
                 f'/FontDescriptor {paper.object(f"<< {about} /FontName /ByHand /Flags 32 /FontFile {first} >>")}',
        'Two': f'/Subtype /Type1 /BaseFont /Serif /FirstChar 32 /LastChar 32 /Widths [250] /Encoding /WinAnsiEncoding '
               f'/FontDescriptor {paper.object(f"<< {about} /FontName /Serif /Flags 32 /MissingWidth 520 /FontFile3 {second} >>")}',
    }
    names = ' '.join(f'/{name} ' + paper.object(f'<< /Type /Font {font} >>') for name, font in fonts.items())
    content = '''BT /One 60 Tf 20 220 Td (aeih\\351) Tj /Named 40 Tf 0 -60 Td (ABC) Tj 2 Tr (AB) Tj 0 Tr /Two 30 Tf 0 -60 Td (Type 1C, 520) Tj
        /Two 12 Tf 0 -30 Td (The quick brown fox) Tj /One 9 Tf 0 -20 Td (aeihaeihaeih) Tj ET'''
    return paper.finish(content, f'/Font << {names} >>')


def locked_with(way, password=''):
    from pypdf import PdfReader, PdfWriter
    out, page = canvas()
    page.setFont('Helvetica', 18)
    page.drawString(20, 240, f'Locked with {way},')
    page.drawString(20, 216, 'but everybody may read it.')
    page.setFillColorRGB(0.8, 0.3, 0)
    page.circle(144, 110, 70, stroke=0, fill=1)
    page.save()
    writer = PdfWriter(PdfReader(out))
    writer.encrypt(password, 'only for changing it', algorithm=way)
    out = BytesIO()
    writer.write(out)
    return out.getvalue()


@document
def locked():
    return locked_with('AES-256')


@document
def locked_long_ago():
    return locked_with('RC4-128')


# These two are opened by `locked.rs`. No picture of them is needed.
@document
def accents_by_the_book():
    # "perché 5 €" as the old way wants it: in PDFDocEncoding.
    return locked_with('RC4-128', b'perch\xe9 5 \xa0')


@document
def accents_as_utf_8():
    # "perché", in the old way as well, and reportlab writes it in UTF-8.
    from reportlab.lib.pdfencrypt import StandardEncryption
    out, page = canvas(encrypt=StandardEncryption('perch\u00e9', strength=128))
    page.drawString(20, 240, 'Locked by reportlab')
    page.save()
    return out.getvalue()


# ---------------------------------------------------------------- reportlab
def canvas(size=(SIDE, SIDE), **options):
    from reportlab.pdfgen.canvas import Canvas
    out = BytesIO()
    return out, Canvas(out, pagesize=size, invariant=1, **options)


@document
def reportlab_fonts():
    out, page = canvas()
    for index, name in enumerate(page.getAvailableFonts()):
        page.setFont(name, 11)
        words = {'Symbol': 'αβγδε ΓΔΣΩ ∫∑√∞ ≤≥≠ ±×÷ ←→', 'ZapfDingbats': '✁✌✓✘★✽❄❤➔➽ ①②③'}
        page.drawString(10, 268 - index * 19, words.get(name) or 'The quick brown fox jumps' + (' over 0123' if 'Cour' not in name else '') + f' {name[:12]}')
    page.save()
    return out.getvalue()


@document
def reportlab_truetype():
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont
    out, page = canvas(encrypt='')
    for index, (name, text) in enumerate((('dejavu/DejaVuSerif', 'Größe, ça va, già'), ('dejavu/DejaVuSans-Bold', 'Ελληνικά Русский'),
                                          ('liberation/LiberationMono-Regular', 'fixed → ± 100 €'), ('liberation/LiberationSerif-Italic', 'Affiche fluide “ok”'))):
        pdfmetrics.registerFont(TTFont(name, f'/usr/share/fonts/truetype/{name}.ttf'))
        for size, y in ((26, 0), (12, 22), (8, 36)):
            page.setFont(name, size)
            page.drawString(10, 255 - index * 68 - y, text)
    page.save()
    return out.getvalue()


@document
def reportlab_drawing():
    from reportlab.lib import colors
    out, page = canvas()
    page.linearGradient(10, 200, 130, 280, (colors.gold, colors.crimson, colors.navy), (0, 0.4, 1), extend=False)
    page.radialGradient(210, 230, 50, (colors.white, colors.teal), extend=False)
    page.setFillAlpha(0.5)
    for index, colour in enumerate((colors.red, colors.green, colors.blue)):
        page.setFillColor(colour)
        page.circle(60 + index * 30, 150, 30, stroke=0, fill=1)
    page.setFillAlpha(1)
    page.setFillColorCMYK(0.7, 0.1, 0.8, 0.1)
    page.setStrokeColor(colors.black)
    page.setDash(6, 3)
    page.roundRect(180, 120, 90, 60, 12, fill=1)
    page.setDash()
    path = page.beginPath()
    path.moveTo(60, 20)
    for corner in range(1, 5):
        path.lineTo(60 + 50 * math.sin(corner * 4 * math.pi / 5), 70 - 50 * math.cos(corner * 4 * math.pi / 5))
    path.close()
    page.clipPath(path, stroke=1, fill=0)
    page.linearGradient(10, 20, 110, 120, (colors.orange, colors.purple))
    page.save()
    return out.getvalue()


@document
def reportlab_report():
    from reportlab.graphics.charts.barcharts import VerticalBarChart
    from reportlab.graphics.shapes import Drawing
    from reportlab.lib import colors
    from reportlab.lib.styles import getSampleStyleSheet
    from reportlab.platypus import Paragraph, SimpleDocTemplate, Table
    out, styles = BytesIO(), getSampleStyleSheet()
    table = Table([['Month', 'Sold', 'Change'], ['January', '1,204', '+3 %'], ['February', '987', '-18 %']],
                  style=[('GRID', (0, 0), (-1, -1), 0.25, colors.grey), ('BACKGROUND', (0, 0), (-1, 0), colors.lightblue)])
    chart = VerticalBarChart()
    chart.data, chart.width, chart.height, chart.x, chart.y = [(13, 5, 20, 22), (14, 10, 21, 28)], 190, 70, 30, 15
    drawing = Drawing(240, 95)
    drawing.add(chart)
    text = 'A paragraph that is <b>set</b> in <i>lines</i> of the same width, with a <font color="blue">coloured</font> word in it.'
    SimpleDocTemplate(out, pagesize=(SIDE, SIDE), margins=20, leftMargin=20, rightMargin=20, topMargin=10, bottomMargin=10, invariant=1).build(
        [Paragraph('Report', styles['Heading1']), Paragraph(text, styles['BodyText']), table, drawing])
    return out.getvalue()


@document
def reportlab_form():
    out, page = canvas()
    page.drawString(10, 260, 'What is filled in:')
    form = page.acroForm
    form.textfield(name='name', x=10, y=220, width=150, height=24, value='A name', borderStyle='inset')
    form.checkbox(name='yes', x=180, y=220, checked=True, buttonStyle='check')
    form.checkbox(name='no', x=220, y=220, checked=False, buttonStyle='cross')
    form.radio(name='one', value='a', x=10, y=180, selected=True)
    form.radio(name='one', value='b', x=50, y=180, selected=False)
    form.choice(name='list', x=100, y=180, width=100, height=20, options=['First', 'Second'], value='Second')
    page.save()
    return out.getvalue()


# ---------------------------------------------------------------- LibreOffice
OFFICE = '''<?xml version="1.0" encoding="UTF-8"?><office:document office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.{kind}"
 xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
 xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
 xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
 xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0">
<office:styles>{styles}</office:styles><office:automatic-styles><style:page-layout style:name="page"><style:page-layout-properties
 fo:page-width="4in" fo:page-height="4in" fo:margin="0.2in"/></style:page-layout>{looks}</office:automatic-styles>
<office:master-styles><style:master-page style:name="{page}" style:page-layout-name="page" {drawing}/></office:master-styles>
<office:body><office:{kind}>{body}</office:{kind}></office:body></office:document>'''


def office(ending, reader, export, **parts):
    with tempfile.TemporaryDirectory() as folder:
        source = os.path.join(folder, f'page.{ending}')
        with open(source, 'w', encoding='utf-8') as file:
            file.write(OFFICE.format(**{'styles': '', 'looks': '', 'page': 'Standard', 'drawing': '', **parts}))
        subprocess.run(['libreoffice', f'-env:UserInstallation=file://{folder}/profile', '--headless',
                        f'--infilter={reader}', '--convert-to', f'pdf:{export}',
                        '--outdir', folder, source], check=True, capture_output=True)
        with open(os.path.join(folder, 'page.pdf'), 'rb') as file:
            return file.read()


def looks(name, family, properties):
    return f'<style:style style:name="{name}" style:family="{family}">{properties}</style:style>'


@document
def office_letter():
    font = 'style:font-name="{0}" fo:font-family="{0}"'
    styles = (looks('big', 'paragraph', f'<style:text-properties {font.format("Liberation Serif")} fo:font-size="22pt" fo:font-weight="bold" fo:color="#204080"/>')
              + looks('body', 'paragraph', '<style:paragraph-properties fo:text-align="justify" fo:margin-bottom="0.08in"/>'
                      f'<style:text-properties {font.format("Liberation Serif")} fo:font-size="10pt"/>')
              + looks('marked', 'text', '<style:text-properties fo:background-color="#ffff80" style:text-underline-style="solid" fo:font-style="italic"/>')
              + looks('cell', 'table-cell', '<style:table-cell-properties fo:border="0.5pt solid #808080" fo:padding="0.04in" fo:background-color="#eef4ff"/>'))
    cell = '<table:table-cell table:style-name="cell"><text:p text:style-name="body">{}</text:p></table:table-cell>'
    rows = ''.join('<table:table-row>' + ''.join(cell.format(text) for text in row) + '</table:table-row>'
                   for row in (('Item', 'Price'), ('Ink', '12.50 €'), ('Paper', '4.00 €')))
    words = 'A letter has lines that end at the same place, so the spaces between its words are of many sizes, and <text:span text:style-name="marked">some words</text:span> stand out. '
    return office('fodt', 'OpenDocument Text Flat XML', 'writer_pdf_Export', kind='text', looks=styles,
                  body='<text:p text:style-name="big">Dear reader,</text:p>' + f'<text:p text:style-name="body">{words * 2}</text:p>' * 2
                  + f'<table:table><table:table-column table:number-columns-repeated="2"/>{rows}</table:table>')


@document
def office_drawing():
    fade = ('<draw:gradient draw:name="fade" draw:style="{}" draw:start-color="#ffd000" draw:end-color="#a00060" draw:angle="45deg" draw:border="10%" draw:cx="50%" draw:cy="50%"/>')
    styles = (fade.format('linear') + fade.format('radial').replace('"fade"', '"round"')
              + '<draw:hatch draw:name="hatch" draw:style="double" draw:color="#3060a0" draw:distance="0.06in" draw:rotation="450"/>'
              + '<draw:opacity draw:name="see" draw:style="linear" draw:start="100%" draw:end="10%" draw:angle="0deg"/>')
    kinds = {
        'one': 'draw:fill="gradient" draw:fill-gradient-name="fade" draw:shadow="visible" draw:shadow-offset-x="0.06in" draw:shadow-offset-y="0.06in" draw:shadow-opacity="50%"',
        'two': 'draw:fill="gradient" draw:fill-gradient-name="round" draw:stroke="none"',
        'three': 'draw:fill="hatch" draw:fill-hatch-name="hatch" svg:stroke-width="0.03in" svg:stroke-color="#c00000"',
        'four': 'draw:fill="solid" draw:fill-color="#008040" draw:opacity-name="see" draw:stroke="none"',
        'five': 'draw:fill="solid" draw:fill-color="#4040ff" draw:opacity="40%" draw:stroke="none"',
    }
    styles = styles + ''.join(looks(name, 'graphic', f'<style:graphic-properties {what}/>') for name, what in kinds.items())
    place = 'svg:x="{}in" svg:y="{}in" svg:width="{}in" svg:height="{}in"'
    body = ('<draw:page draw:master-page-name="Standard">'
            + f'<draw:rect draw:style-name="one" {place.format(0.3, 0.3, 1.4, 0.9)}/>'
            + f'<draw:ellipse draw:style-name="two" {place.format(2.1, 0.3, 1.4, 1.1)}/>'
            + f'<draw:ellipse draw:style-name="three" {place.format(0.3, 1.6, 1.4, 1.0)}/>'
            + f'<draw:rect draw:style-name="four" {place.format(1.9, 1.7, 1.7, 0.9)}/>'
            + f'<draw:rect draw:style-name="five" {place.format(1.2, 2.2, 1.2, 1.4)}/></draw:page>')
    return office('fodg', 'OpenDocument Drawing Flat XML', 'draw_pdf_Export', kind='drawing', styles=styles, body=body, drawing='draw:style-name=""')


# ---------------------------------------------------------------- Chrome
def chrome(body, look=''):
    html = ('<!doctype html><meta charset=utf-8><style>@page { size: 288pt 288pt; margin: 12pt } body { margin: 0; '
            f'font: 10pt "Liberation Sans"; -webkit-print-color-adjust: exact }} {look}</style>{body}')
    with tempfile.TemporaryDirectory() as folder:
        with open(os.path.join(folder, 'page.html'), 'w', encoding='utf-8') as file:
            file.write(html)
        subprocess.run(['google-chrome', '--headless', '--no-sandbox', '--disable-gpu', f'--user-data-dir={folder}/profile', '--no-pdf-header-footer',
                        f'--print-to-pdf={folder}/page.pdf', f'file://{folder}/page.html'], check=True, capture_output=True)
        with open(os.path.join(folder, 'page.pdf'), 'rb') as file:
            return file.read()


@document
def chrome_article():
    return chrome('''<h1>An article</h1><p>With <b>bold</b>, <i>italic</i>, <code>fixed</code> and <a href="https://example.org">linked</a> words,
        in a column of its own. <span class=faint>And some that are faint.</span></p><ul><li>First<li>Second</ul>
        <table><tr><th>one<th>two<tr><td>1,234.5<td>€ 9</table><blockquote>Somebody has said this before.</blockquote>''',
                  '''h1 { font-family: "Liberation Serif"; margin: 0 } .faint { opacity: 0.4 } td, th { border: 1px solid #888; padding: 3pt 9pt }
        table { border-collapse: collapse } blockquote { border-left: 4px solid #c60; background: #fea; padding: 6pt; border-radius: 0 9pt 9pt 0 }''')


@document
def chrome_boxes():
    return chrome('<div class=a>shadow</div><div class=b></div><div class=c></div><div class=d></div><div class=e>turned</div><div class=f>A</div>', '''
        div { position: absolute; width: 100px; height: 80px; border-radius: 12px; text-align: center }
        .a { background: linear-gradient(90deg, #fc0, #03c); box-shadow: 5px 5px 10px #0008; left: 10px; top: 10px }
        .b { background: radial-gradient(circle, #fff, #0a7 60%, #024); left: 140px; top: 10px }
        .c { background: conic-gradient(red, yellow, lime, aqua, blue, magenta, red); left: 10px; top: 120px; border: 3px dashed #333 }
        .d { background: repeating-linear-gradient(45deg, #c33 0 8px, #fff 8px 16px); left: 150px; top: 120px; opacity: 0.6 }
        .e { background: #9cf; transform: rotate(20deg) skewX(10deg); left: 30px; top: 240px }
        .f { background: #f80; mix-blend-mode: multiply; left: 120px; top: 170px; font: bold 60px "Liberation Serif"; color: #06c }''')


@document
def chrome_picture():
    return chrome('''<svg width=340 height=340 viewBox="0 0 340 340"><defs>
        <linearGradient id=g x2=0 y2=1><stop stop-color=red /><stop offset=1 stop-color=blue /></linearGradient>
        <pattern id=p width=14 height=14 patternUnits=userSpaceOnUse patternTransform="rotate(30)"><circle cx=5 cy=5 r=4 fill=green /></pattern>
        <mask id=m><rect width=340 height=340 fill=url(#w) /></mask>
        <linearGradient id=w><stop stop-color=white /><stop offset=1 stop-color=black /></linearGradient>
        <clipPath id=c><path d="M60 170 L110 270 L10 270 Z"/></clipPath></defs>
        <path d="M10 10 h120 a40 40 0 0 1 0 100 h-120 z" fill=url(#g) stroke=black />
        <rect x=190 y=10 width=130 height=110 rx=20 fill=url(#p) stroke=green stroke-width=3 />
        <rect y=130 width=340 height=30 fill="#a0a" mask=url(#m) />
        <g clip-path=url(#c)><rect y=170 width=340 height=60 fill=orange /><rect y=230 width=340 height=60 fill=teal /></g>
        <circle cx=200 cy=230 r=50 fill=none stroke=purple stroke-width=8 stroke-dasharray="12 6" stroke-linecap=round />
        <g opacity=.5><rect x=230 y=180 width=60 height=60 fill=navy /><rect x=260 y=210 width=60 height=60 fill=gold /></g>
        <text x=20 y=320 font-size=34 font-family="Liberation Serif" fill=none stroke=black>Outlined</text></svg>''')


@document
def chrome_letters():
    return chrome('''<p style="font: 20pt IPAGothic">日本語の文章です。<p style="font: 18pt 'DejaVu Sans'" dir=rtl>שלום العربية<p style="font: 30pt 'Noto Color Emoji'; margin: 0">😀🚀🍎
        <p style="font: 16pt 'DejaVu Serif'">a&#x301; ﬁn ½ ∮ ℵ Ж<p style="font: 14pt IPAGothic; writing-mode: vertical-rl; position: absolute; right: 10pt; top: 80pt; height: 170pt; margin: 0">縦書きの文章「です」。''')


# ---------------------------------------------------------------- what another program shows
BY_PDFIUM = (
    # Their letters are not in the document but have to be in the program that shows it,
    # and Poppler takes what it finds on the computer.
    'gradients-as-paint', 'locked', 'locked-long-ago', 'objects-packed-together', 'reportlab-drawing', 'reportlab-fonts',
    'reportlab-form', 'reportlab-report', 'text-modes', 'turned-page',
    # Poppler does not draw a line whose dashes have no length, puts every tile on whole
    # pixels, and makes thin lines paler.
    'lines', 'tiles', 'office-drawing')


def seen(name):
    if name.startswith('accents-'):
        return
    document = os.path.join(here, f'{name}.pdf')
    if name in BY_PDFIUM:
        import pypdfium2
        pages = pypdfium2.PdfDocument(document)
        pages.init_forms()
        image = pages[0].render(scale=1).to_pil().convert('RGB')
    else:
        shown = subprocess.run(['pdftoppm', '-r', '72', '-cropbox', '-f', '1', '-l', '1', document], check=True, capture_output=True).stdout
        image = Image.open(BytesIO(shown))
    image.save(os.path.join(here, f'{name}.seen.png'), optimize=True)


for name in sys.argv[1:] or DOCUMENTS:
    data = DOCUMENTS[name]()
    with open(os.path.join(here, f'{name}.pdf'), 'wb') as file:
        file.write(data)
    seen(name)
    print(f'{name}: {len(data)} bytes')
